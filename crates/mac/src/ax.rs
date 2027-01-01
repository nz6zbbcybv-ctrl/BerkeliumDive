//! A thin, owned wrapper around the parts of Apple's Accessibility API we use.

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFGetTypeID, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use std::ffi::c_void;

type AXRef = *const c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXRef;
    fn AXUIElementCopyElementAtPosition(app: AXRef, x: f32, y: f32, out: *mut AXRef) -> i32;
    fn AXUIElementCreateSystemWide() -> AXRef;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementGetPid(e: AXRef, pid: *mut i32) -> i32;
    fn AXUIElementCopyAttributeValue(e: AXRef, name: CFStringRef, out: *mut CFTypeRef) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(e: AXRef, names: CFArrayRef, options: u32, out: *mut CFArrayRef) -> i32;
    fn AXUIElementSetAttributeValue(e: AXRef, name: CFStringRef, value: CFTypeRef) -> i32;
    fn AXUIElementCopyActionNames(e: AXRef, out: *mut CFArrayRef) -> i32;
    fn AXUIElementPerformAction(e: AXRef, name: CFStringRef) -> i32;
    fn AXUIElementSetMessagingTimeout(e: AXRef, seconds: f32) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(v: CFTypeRef, kind: u32, out: *mut c_void) -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
}

pub fn trusted(prompt: bool) -> bool {
    let key = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::from(prompt).as_CFType())]);
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 }
}

/// One control in some app.
#[derive(Clone)]
pub struct Node(CFType);

impl PartialEq for Node {
    fn eq(&self, other: &Node) -> bool {
        self.0 == other.0 // CFEqual: the same control, not the same reference.
    }
}

impl Node {
    /// Takes ownership of a reference returned by a Create or Copy function.
    unsafe fn owned(r: AXRef) -> Node {
        Node(CFType::wrap_under_create_rule(r))
    }
    fn raw(&self) -> AXRef {
        self.0.as_CFTypeRef()
    }

    pub fn app(pid: i32) -> Node {
        let n = unsafe { Node::owned(AXUIElementCreateApplication(pid)) };
        // An app that has hung must not hang us.
        unsafe { AXUIElementSetMessagingTimeout(n.raw(), 1.5) };
        n
    }

    pub fn focused_app() -> Option<i32> {
        let system = unsafe { Node::owned(AXUIElementCreateSystemWide()) };
        unsafe { AXUIElementSetMessagingTimeout(system.raw(), 1.0) };
        system.node("AXFocusedApplication")?.pid()
    }

    /// The app that owns whatever is at this place on screen.
    pub fn owner_at(x: f64, y: f64) -> Option<i32> {
        let system = unsafe { Node::owned(AXUIElementCreateSystemWide()) };
        unsafe { AXUIElementSetMessagingTimeout(system.raw(), 1.0) };
        let mut out = std::ptr::null();
        let rc = unsafe { AXUIElementCopyElementAtPosition(system.raw(), x as f32, y as f32, &mut out) };
        (rc == 0 && !out.is_null()).then(|| unsafe { Node::owned(out) }).and_then(|n| n.pid())
    }

    pub fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        (unsafe { AXUIElementGetPid(self.raw(), &mut pid) } == 0).then_some(pid)
    }

    pub fn get(&self, name: &str) -> Option<CFType> {
        let mut out: CFTypeRef = std::ptr::null();
        let rc = unsafe { AXUIElementCopyAttributeValue(self.raw(), CFString::new(name).as_concrete_TypeRef(), &mut out) };
        (rc == 0 && !out.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(out) })
    }

    /// Reads several attributes in one round trip, which is what makes reading
    /// a whole window quick. Missing ones come back as None.
    pub fn many(&self, names: &CFArray<CFString>) -> Vec<Option<CFType>> {
        let mut out: CFArrayRef = std::ptr::null();
        let rc = unsafe { AXUIElementCopyMultipleAttributeValues(self.raw(), names.as_concrete_TypeRef(), 0, &mut out) };
        if rc != 0 || out.is_null() {
            return vec![None; names.len() as usize];
        }
        let values: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(out) };
        values.iter().map(|v| (!is_error(&v)).then(|| v.clone())).collect()
    }

    pub fn node(&self, name: &str) -> Option<Node> {
        self.get(name).and_then(as_node)
    }
    pub fn nodes(&self, name: &str) -> Vec<Node> {
        self.get(name).map(as_nodes).unwrap_or_default()
    }
    pub fn text(&self, name: &str) -> String {
        self.get(name).map(as_text).unwrap_or_default()
    }
    pub fn flag(&self, name: &str) -> Option<bool> {
        self.get(name)?.downcast::<CFBoolean>().map(Into::into)
    }

    pub fn set(&self, name: &str, value: &impl TCFType) -> bool {
        unsafe { AXUIElementSetAttributeValue(self.raw(), CFString::new(name).as_concrete_TypeRef(), value.as_CFTypeRef()) == 0 }
    }
    pub fn set_flag(&self, name: &str, value: bool) -> bool {
        self.set(name, &CFBoolean::from(value))
    }
    pub fn set_text(&self, name: &str, value: &str) -> bool {
        self.set(name, &CFString::new(value))
    }

    /// Selects this in the list that holds it, such as an icon in a folder.
    pub fn select_in_list(&self) -> bool {
        let mut chain = vec![self.clone()];
        for _ in 0..5 {
            let Some(up) = chain.last().and_then(|n| n.node("AXParent")) else { return false };
            // Some lists want the item itself, others the box around it.
            for item in &chain {
                let one = CFArray::from_CFTypes(std::slice::from_ref(&item.0));
                if up.set("AXSelectedChildren", &one) {
                    up.set_flag("AXFocused", true);
                    // The list says yes before the app has caught up.
                    std::thread::sleep(std::time::Duration::from_millis(350));
                    if self.flag("AXSelected") == Some(true) || self.text("AXSelected") == "1" {
                        return true;
                    }
                }
            }
            chain.push(up);
        }
        false
    }

    /// Selects a file in Finder, whichever view it is in. Icons accept
    /// "AXSelected" and then ignore it, so only a list row is asked that way.
    pub fn choose(&self) -> bool {
        if self.text("AXRole") == "AXRow" { self.set_flag("AXSelected", true) } else { self.select_in_list() }
    }

    /// True if something inside is called this. Gives up on huge windows.
    pub fn holds(&self, name: &str, left: &mut usize) -> bool {
        if *left == 0 {
            return false;
        }
        *left -= 1;
        let here = match self.text("AXRole").as_str() {
            "AXImage" => self.text("AXTitle") == name || self.text("AXDescription") == name,
            "AXStaticText" | "AXTextField" => self.text("AXValue") == name,
            _ => false,
        };
        here || self.nodes("AXChildren").iter().any(|c| c.holds(name, left))
    }

    /// Selects part of the text, counted the way macOS counts it (UTF-16).
    pub fn select(&self, start: usize, len: usize) -> bool {
        let range = [start as isize, len as isize];
        let v = unsafe { AXValueCreate(4, range.as_ptr() as *const c_void) };
        !v.is_null() && self.set("AXSelectedTextRange", &unsafe { CFType::wrap_under_create_rule(v) })
    }

    pub fn actions(&self) -> Vec<String> {
        let mut out: CFArrayRef = std::ptr::null();
        if unsafe { AXUIElementCopyActionNames(self.raw(), &mut out) } != 0 || out.is_null() {
            return vec![];
        }
        let names: CFArray<CFString> = unsafe { CFArray::wrap_under_create_rule(out) };
        names.iter().map(|n| n.to_string()).collect()
    }

    /// A menu item or button that opens a dialog may not reply until the dialog
    /// closes. That is a timeout (-25204), and the press did happen.
    pub fn perform(&self, action: &str) -> bool {
        let rc = unsafe { AXUIElementPerformAction(self.raw(), CFString::new(action).as_concrete_TypeRef()) };
        rc == 0 || rc == -25204
    }
}

fn is_error(v: &CFType) -> bool {
    // Failed attributes arrive as an AXValue holding an error code (kind 5).
    let mut code = 0i32;
    unsafe {
        CFGetTypeID(v.as_CFTypeRef()) == AXValueGetTypeID()
            && AXValueGetValue(v.as_CFTypeRef(), 5, &mut code as *mut _ as *mut c_void) != 0
    }
}

pub fn as_node(v: CFType) -> Option<Node> {
    (unsafe { CFGetTypeID(v.as_CFTypeRef()) == AXUIElementGetTypeID() }).then_some(Node(v))
}

pub fn as_nodes(v: CFType) -> Vec<Node> {
    if unsafe { CFGetTypeID(v.as_CFTypeRef()) } != CFArray::<CFType>::type_id() {
        return vec![];
    }
    let list: CFArray<CFType> = unsafe { CFArray::wrap_under_get_rule(v.as_CFTypeRef() as CFArrayRef) };
    list.iter().filter_map(|n| as_node(n.clone())).collect()
}

pub fn as_text(v: CFType) -> String {
    use core_foundation::number::CFNumber;
    if let Some(s) = v.downcast::<CFString>() {
        return s.to_string();
    }
    if let Some(b) = v.downcast::<CFBoolean>() {
        return if b.into() { "on" } else { "off" }.into();
    }
    match v.downcast::<CFNumber>() {
        Some(n) => match (n.to_i64(), n.to_f64()) {
            (Some(i), _) => i.to_string(),
            (_, Some(f)) => format!("{f:.2}"),
            _ => String::new(),
        },
        None => String::new(),
    }
}

pub fn as_rect(origin: &Option<CFType>, size: &Option<CFType>) -> Option<CGRect> {
    let (mut p, mut s) = (CGPoint::new(0., 0.), CGSize::new(0., 0.));
    let ok = unsafe {
        AXValueGetValue(origin.as_ref()?.as_CFTypeRef(), 1, &mut p as *mut _ as *mut c_void) != 0
            && AXValueGetValue(size.as_ref()?.as_CFTypeRef(), 2, &mut s as *mut _ as *mut c_void) != 0
    };
    ok.then(|| CGRect::new(&p, &s))
}
