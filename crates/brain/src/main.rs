//! Runs one local model. Requests arrive on stdin, one JSON object per line,
//! and answers leave on stdout. It locks itself off the network before it
//! opens the model, and it exits when stdin closes, which frees all its memory.

use llama_cpp_2::context::params::{KvCacheType, LlamaContextParams};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::mtmd::{mtmd_default_marker, MtmdBitmap, MtmdContext, MtmdContextParams, MtmdInputText};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::data::LlamaTokenData;
use llama_cpp_2::token::data_array::LlamaTokenDataArray;
use llama_cpp_2::token::LlamaToken;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc::channel, Arc};
use std::time::Instant;

const CONTEXT: u32 = 12288;
/// Stop is noticed between batches, so smaller is more responsive.
const BATCH: usize = 512;
/// A picture becomes up to this many tokens, which have to be read in one go.
const PICTURE: u32 = 1120;
/// The side of the square that becomes one token.
const TILE: f32 = 48.;

#[derive(Deserialize)]
struct Request {
    system: String,
    user: String,
    grammar: String,
    /// How the answer begins. The grammar and the reply leave it out.
    #[serde(default)]
    start: String,
    max_tokens: usize,
    #[serde(default)]
    picture: Option<Picture>,
}

#[derive(Deserialize)]
struct Picture {
    w: u32,
    h: u32,
    /// Three bytes a pixel, as base64.
    rgb: String,
    /// How many tokens to spend on it. Fewer is faster.
    detail: u32,
}

#[derive(Serialize, Default)]
struct Reply {
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    prompt_tokens: usize,
    reused_tokens: usize,
    output_tokens: usize,
    millis: u128,
}

impl Picture {
    fn print(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (self.w, self.h, self.detail, &self.rgb).hash(&mut h);
        h.finish()
    }
    /// Small icons are easier to tell apart in a larger picture, so a small one
    /// is stretched to about as much as the model can take in.
    fn enlarged(&self) -> Res<(u32, u32, Vec<u8>)> {
        use base64::Engine;
        let old = base64::engine::general_purpose::STANDARD.decode(&self.rgb)?;
        let (w, h) = (self.w as usize, self.h as usize);
        if old.len() != w * h * 3 || w < 2 || h < 2 {
            return Err("The picture is damaged.".into());
        }
        // Sides are whole numbers of the model's tiles. Otherwise the picture gets
        // black edges, and every place the model points at is a little off.
        let most = self.detail.clamp(1, PICTURE) as f32;
        let f = (most * TILE * TILE / (w * h) as f32).sqrt().min(5.);
        let (mut tw, mut th) = ((w as f32 * f / TILE).round().max(1.), (h as f32 * f / TILE).round().max(1.));
        while tw * th > most {
            if tw * h as f32 > th * w as f32 { tw -= 1. } else { th -= 1. }
        }
        let (nw, nh) = ((tw * TILE) as usize, (th * TILE) as usize);
        let (gx, gy) = (nw as f32 / w as f32, nh as f32 / h as f32);
        let mut new = Vec::with_capacity(nw * nh * 3);
        for y in 0..nh {
            let fy = (y as f32 / gy).min((h - 2) as f32);
            let (y0, ty) = (fy as usize, fy.fract());
            for x in 0..nw {
                let fx = (x as f32 / gx).min((w - 2) as f32);
                let (x0, tx) = (fx as usize, fx.fract());
                for c in 0..3 {
                    let at = |x: usize, y: usize| old[(y * w + x) * 3 + c] as f32;
                    let top = at(x0, y0) * (1. - tx) + at(x0 + 1, y0) * tx;
                    let low = at(x0, y0 + 1) * (1. - tx) + at(x0 + 1, y0 + 1) * tx;
                    new.push((top * (1. - ty) + low * ty) as u8);
                }
            }
        }
        Ok((nw as u32, nh as u32, new))
    }
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// The likeliest token that fits the grammar. Checking the whole vocabulary
/// takes longer than thinking does, so the favourite is checked alone first,
/// and it nearly always fits.
fn choose(ctx: &LlamaContext, at: i32, grammar: &mut LlamaSampler) -> LlamaToken {
    let logits = ctx.get_logits_ith(at);
    let best = (0..logits.len()).fold(0, |best, i| if logits[i] > logits[best] { i } else { best });
    let mut one = LlamaTokenDataArray::new(vec![LlamaTokenData::new(LlamaToken(best as i32), logits[best], 0.)], false);
    grammar.apply(&mut one);
    let token = if one.data[0].logit().is_finite() {
        LlamaToken(best as i32)
    } else {
        let mut all = ctx.token_data_array_ith(at);
        grammar.apply(&mut all);
        all.sample_token_greedy()
    };
    grammar.accept(token);
    token
}

/// Takes in some words. Only the last one's answer is worked out.
fn read(ctx: &mut LlamaContext, batch: &mut LlamaBatch, tokens: &[LlamaToken], from: i32, check: &dyn Fn() -> Result<(), &'static str>) -> Res<()> {
    for (n, chunk) in tokens.chunks(BATCH).enumerate() {
        check()?;
        batch.clear();
        for (i, t) in chunk.iter().enumerate() {
            let at = n * BATCH + i;
            batch.add(*t, from + at as i32, &[0], at + 1 == tokens.len())?;
        }
        ctx.decode(batch)?;
    }
    Ok(())
}

fn main() -> Res<()> {
    berkelium_lock::engage()?;
    let path = std::env::args().nth(1).ok_or("usage: berkelium-brain MODEL.gguf [VISION.gguf]")?;
    let vision = std::env::args().nth(2);

    let mut backend = LlamaBackend::init()?;
    backend.void_logs();
    let model = LlamaModel::load_from_file(&backend, &path, &LlamaModelParams::default().with_n_gpu_layers(999))?;
    let batch_size = if vision.is_some() { PICTURE.max(BATCH as u32) } else { BATCH as u32 };
    let params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(CONTEXT))
        .with_n_batch(batch_size)
        .with_n_ubatch(batch_size)
        .with_type_k(KvCacheType::Q8_0)
        .with_type_v(KvCacheType::Q8_0)
        // Some models keep only a short window of what they read. Keeping all of
        // it is what lets the next step reuse this one.
        .with_swa_full(true)
        // The second is the shelf, below. Both share the same memory.
        .with_n_seq_max(2)
        .with_kv_unified(true)
        .with_flash_attention_policy(1);
    let mut ctx = model.new_context(&backend, params)?;
    let template = model.chat_template(None)?;
    // Gemma 4 marks its turns in a way the library doesn't know yet.
    let gemma = template.to_str().is_ok_and(|t| t.contains("<|turn>"));
    // The larger ones expect to be told that they needn't think aloud.
    let quiet = template.to_str().is_ok_and(|t| t.contains("<|channel>thought\\n<channel|>"));

    let mut out = std::io::stdout().lock();
    writeln!(out, "{{\"ready\":true}}")?;
    out.flush()?;

    // Tokens already in the model's memory. The instructions never change, so
    // each step only pays for the part of the screen that did.
    let mut held: Vec<LlamaToken> = Vec::new();
    // The app's long instructions, kept aside while a short question with
    // instructions of its own is answered. They take half a second to read.
    let mut shelf: Vec<LlamaToken> = Vec::new();
    // Opened when the first picture comes, so text alone costs no extra memory.
    let mut eyes: Option<MtmdContext> = None;
    // The last picture, and where in the model's memory it ends.
    let mut looked: Option<(u64, i32)> = None;
    let cancelled = Arc::new(AtomicBool::new(false));
    let (tx, requests) = channel();
    let flag = cancelled.clone();
    std::thread::spawn(move || {
        // "cancel" is read while the model is busy. A new request clears it.
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            flag.store(line == "cancel", Ordering::SeqCst);
            if line != "cancel" && tx.send(line).is_err() {
                return;
            }
        }
    });
    for line in requests {
        let started = Instant::now();
        let mut answer = |line: &str| -> Res<Reply> {
            let req: Request = serde_json::from_str(line)?;
            // The picture goes between the instructions and the rest.
            let user = if req.picture.is_some() { format!("{}{}", mtmd_default_marker(), req.user.trim()) } else { req.user.trim().to_string() };
            let chat = [
                LlamaChatMessage::new("system".into(), req.system.clone())?,
                LlamaChatMessage::new("user".into(), user.clone())?,
            ];
            let prompt = if gemma {
                format!("<bos><|turn>system\n{}<turn|>\n<|turn>user\n{}<turn|>\n<|turn>model\n{}", req.system.trim(), user, if quiet { "<|channel>thought\n<channel|>" } else { "" })
            } else {
                model.apply_chat_template(&template, &chat, true)?
            };
            let prompt = prompt + &req.start;
            let (prompt, rest) = match prompt.split_once(mtmd_default_marker()) {
                Some((a, b)) if req.picture.is_some() => (a.to_string(), Some(b.to_string())),
                _ => (prompt, None),
            };
            let tokens = model.vocab().tokenize(prompt.as_bytes(), false, true);
            if tokens.len() + req.max_tokens > CONTEXT as usize {
                return Err("The screen has too much on it to fit in the model's memory.".into());
            }
            let check = || if cancelled.load(Ordering::SeqCst) { Err("Stopped.") } else { Ok(()) };
            let mut batch = LlamaBatch::new(BATCH, 1);
            // The same picture after the same instructions is still in memory,
            // so a second question about it only costs the question.
            let print = req.picture.as_ref().map(Picture::print);
            let same = match &looked {
                Some((p, end)) if Some(*p) == print && held == tokens => Some(*end),
                _ => None,
            };
            let keep;
            let mut at;
            if let Some(end) = same {
                keep = end as usize;
                at = end;
                if !ctx.clear_kv_cache_seq(Some(0), Some(keep as u32), None)? {
                    return Err("The picture could not be kept.".into()); // Starts clean next time.
                }
            } else {
                looked = None;
                let alike = |old: &[LlamaToken]| old.iter().zip(&tokens).take_while(|(a, b)| a == b).count().min(tokens.len() - 1);
                let mut shared = alike(&held);
                if alike(&shelf) > shared {
                    shared = alike(&shelf);
                    if !ctx.clear_kv_cache_seq(Some(0), None, None)? {
                        return Err("The model's memory could not be cleared.".into());
                    }
                    ctx.copy_kv_cache_seq(1, 0, None, Some(shared as u32))?;
                    held.clone_from(&shelf);
                } else if !shelf.is_empty() && shared < shelf.len() && shelf.len() + tokens.len() + PICTURE as usize + req.max_tokens > CONTEXT as usize {
                    ctx.clear_kv_cache_seq(Some(1), None, None)?; // Its room is needed.
                    shelf.clear();
                }
                // Some models can't forget only the end. Then start again.
                if !ctx.clear_kv_cache_seq(Some(0), Some(shared as u32), None)? {
                    ctx.clear_kv_cache();
                    shelf.clear();
                    shared = 0;
                }
                keep = shared;
                held.truncate(keep);
                read(&mut ctx, &mut batch, &tokens[keep..], keep as i32, &check)?;
                held.extend_from_slice(&tokens[keep..]);
                at = held.len() as i32;
                // With a picture, this much is only the instructions.
                if req.picture.is_some() && held.len() > BATCH && held != shelf {
                    ctx.clear_kv_cache_seq(Some(1), None, None)?;
                    ctx.copy_kv_cache_seq(0, 1, None, Some(held.len() as u32))?;
                    shelf.clone_from(&held);
                }
            }
            if let (Some(p), Some(rest)) = (&req.picture, rest) {
                if same.is_none() {
                    let file = vision.as_ref().ok_or("This model can't look at pictures.")?;
                    if eyes.is_none() {
                        let setup = MtmdContextParams { image_max_tokens: PICTURE as i32, print_timings: false, ..Default::default() };
                        eyes = Some(MtmdContext::init_from_file(file, &model, &setup)?);
                    }
                    let eyes = eyes.as_mut().expect("just opened");
                    let (w, h, rgb) = p.enlarged()?;
                    let image = MtmdBitmap::from_image_data(w, h, &rgb)?;
                    let text = MtmdInputText { text: mtmd_default_marker().to_string(), add_special: false, parse_special: true };
                    let parts = eyes.tokenize(text, &[&image])?;
                    if held.len() + parts.total_tokens() + req.max_tokens > CONTEXT as usize {
                        return Err("The screen has too much on it to fit in the model's memory.".into());
                    }
                    check()?;
                    at = parts.eval_chunks(eyes, &mut ctx, at, 0, batch_size as i32, true)?;
                    looked = print.map(|p| (p, at));
                }
                let rest = model.vocab().tokenize(rest.as_bytes(), false, true);
                if at as usize + rest.len() + req.max_tokens > CONTEXT as usize {
                    return Err("The screen has too much on it to fit in the model's memory.".into());
                }
                read(&mut ctx, &mut batch, &rest, at, &check)?;
                at += rest.len() as i32;
            }
            let mut last = batch.n_tokens() - 1;

            if req.max_tokens == 0 {
                return Ok(Reply { prompt_tokens: tokens.len(), reused_tokens: keep, ..Default::default() }); // Only reading ahead.
            }
            let mut grammar = LlamaSampler::grammar(&model, &req.grammar, "root")?;
            let mut bytes = Vec::new();
            let mut count = 0;
            while count < req.max_tokens {
                check()?;
                let token = choose(&ctx, last, &mut grammar);
                if model.vocab().is_eog(token) {
                    break;
                }
                bytes.extend(model.vocab().token_to_piece(token, false, None));
                count += 1;
                batch.clear();
                batch.add(token, at, &[0], true)?;
                ctx.decode(&mut batch)?;
                at += 1;
                last = 0;
                // What follows a picture is read again next time.
                if req.picture.is_none() {
                    held.push(token);
                }
            }
            Ok(Reply {
                text: Some(String::from_utf8_lossy(&bytes).into_owned()),
                prompt_tokens: tokens.len(),
                reused_tokens: keep,
                output_tokens: count,
                ..Default::default()
            })
        };
        let mut reply = match answer(&line) {
            Ok(r) => r,
            Err(e) => {
                // What was already read is still good after a stop. After
                // anything else, start clean.
                if !cancelled.load(Ordering::SeqCst) {
                    held.clear();
                    shelf.clear();
                    looked = None;
                    ctx.clear_kv_cache();
                }
                Reply { error: Some(e.to_string()), ..Default::default() }
            }
        };
        reply.millis = started.elapsed().as_millis();
        serde_json::to_writer(&mut out, &reply)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}
