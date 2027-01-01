//! Runs one local model. Requests arrive on stdin, one JSON object per line,
//! and answers leave on stdout. It locks itself off the network before it
//! opens the model, and it exits when stdin closes, which frees all its memory.

use llama_cpp_2::context::params::{KvCacheType, LlamaContextParams};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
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

#[derive(Deserialize)]
struct Request {
    system: String,
    user: String,
    grammar: String,
    max_tokens: usize,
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

fn main() -> Res<()> {
    berkelium_lock::engage()?;
    let path = std::env::args().nth(1).ok_or("usage: berkelium-brain MODEL.gguf")?;

    let mut backend = LlamaBackend::init()?;
    backend.void_logs();
    let model = LlamaModel::load_from_file(&backend, &path, &LlamaModelParams::default().with_n_gpu_layers(999))?;
    let params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(CONTEXT))
        .with_n_batch(BATCH as u32)
        .with_type_k(KvCacheType::Q8_0)
        .with_type_v(KvCacheType::Q8_0)
        // Some models keep only a short window of what they read. Keeping all of
        // it is what lets the next step reuse this one.
        .with_swa_full(true)
        .with_flash_attention_policy(1);
    let mut ctx = model.new_context(&backend, params)?;
    let template = model.chat_template(None)?;
    // Gemma 4 marks its turns in a way the library doesn't know yet.
    let gemma = template.to_str().is_ok_and(|t| t.contains("<|turn>"));

    let mut out = std::io::stdout().lock();
    writeln!(out, "{{\"ready\":true}}")?;
    out.flush()?;

    // Tokens already in the model's memory. The instructions never change, so
    // each step only pays for the part of the screen that did.
    let mut held: Vec<LlamaToken> = Vec::new();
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
            let chat = [
                LlamaChatMessage::new("system".into(), req.system.clone())?,
                LlamaChatMessage::new("user".into(), req.user.clone())?,
            ];
            let prompt = if gemma {
                format!("<bos><|turn>system\n{}<turn|>\n<|turn>user\n{}<turn|>\n<|turn>model\n", req.system.trim(), req.user.trim())
            } else {
                model.apply_chat_template(&template, &chat, true)?
            };
            let tokens = model.vocab().tokenize(prompt.as_bytes(), false, true);
            if tokens.len() + req.max_tokens > CONTEXT as usize {
                return Err("The screen has too much on it to fit in the model's memory.".into());
            }
            let mut keep = held.iter().zip(&tokens).take_while(|(a, b)| a == b).count();
            keep = keep.min(tokens.len() - 1);
            // Some models can't forget only the end. Then start again.
            if !ctx.clear_kv_cache_seq(Some(0), Some(keep as u32), None)? {
                ctx.clear_kv_cache();
                keep = 0;
            }
            held.truncate(keep);

            let mut batch = LlamaBatch::new(BATCH, 1);
            let fresh = &tokens[keep..];
            let check = || if cancelled.load(Ordering::SeqCst) { Err("Stopped.") } else { Ok(()) };
            for (n, chunk) in fresh.chunks(BATCH).enumerate() {
                check()?;
                batch.clear();
                for (i, t) in chunk.iter().enumerate() {
                    let at = keep + n * BATCH + i;
                    batch.add(*t, at as i32, &[0], at + 1 == tokens.len())?;
                }
                ctx.decode(&mut batch)?;
                held.extend_from_slice(chunk);
            }

            if req.max_tokens == 0 {
                return Ok(Reply { prompt_tokens: tokens.len(), reused_tokens: keep, ..Default::default() }); // Only reading ahead.
            }
            let mut grammar = LlamaSampler::grammar(&model, &req.grammar, "root")?;
            let mut bytes = Vec::new();
            let mut count = 0;
            while count < req.max_tokens {
                check()?;
                let token = choose(&ctx, batch.n_tokens() - 1, &mut grammar);
                if model.vocab().is_eog(token) {
                    break;
                }
                bytes.extend(model.vocab().token_to_piece(token, false, None));
                count += 1;
                batch.clear();
                batch.add(token, held.len() as i32, &[0], true)?;
                ctx.decode(&mut batch)?;
                held.push(token);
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
