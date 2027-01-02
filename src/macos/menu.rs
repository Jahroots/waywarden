//! A menu with a search field, in a panel that takes the keyboard without making its program active:
//! the browser stays in front and keeps its focused field.
#![allow(clippy::missing_transmute_annotations)]

use super::ax::{cf, string};
use crate::Action;
use std::{cell::{Cell, RefCell}, ffi::{CStr, c_char, c_void}, mem::transmute, ptr::null, time::Duration};

type Id = *const c_void;
type Sel = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect(f64, f64, f64, f64);
#[repr(C)]
#[derive(Clone, Copy)]
struct Point(f64, f64);
#[repr(C)]
struct Super(Id, Id);

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_msgSendSuper();
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    fn class_addMethod(class: Id, sel: Sel, code: unsafe extern "C" fn(), types: *const c_char) -> bool;
    fn objc_registerClassPair(class: Id);
    fn objc_autoreleasePoolPush() -> Id;
    fn objc_autoreleasePoolPop(pool: Id);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSDefaultRunLoopMode: Id;
}

/// `msg!(receiver, c"name:", value => type; returned type)`
macro_rules! msg {
    ($to:expr, $sel:expr $(, $arg:expr => $t:ty)*; $ret:ty) => {
        transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(Id, Sel $(, $t)*) -> $ret>(objc_msgSend)(
            $to, sel_registerName($sel.as_ptr()) $(, $arg)*)
    };
}

fn class(name: &CStr) -> Id {
    unsafe { objc_getClass(name.as_ptr()) }
}

thread_local! {
    static ITEMS: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    /// The items that match the search.
    static ROWS: RefCell<Vec<usize>> = const { RefCell::new(vec![]) };
    static SEARCH: RefCell<String> = const { RefCell::new(String::new()) };
    /// The search field and the table.
    static VIEWS: Cell<(Id, Id)> = const { Cell::new((null(), null())) };
    /// The panel and its message, made once and used again.
    static PANEL: Cell<(Id, Id)> = const { Cell::new((null(), null())) };
    static DONE: Cell<Option<Option<(usize, Action)>>> = const { Cell::new(None) };
}

/// The items that contain every word of the search.
fn matching(items: &[String], search: &str) -> Vec<usize> {
    let search = search.to_lowercase();
    let has = |item: &String| {
        let item = item.to_lowercase();
        search.split_whitespace().all(|word| item.contains(word))
    };
    (0..items.len()).filter(|i| has(&items[*i])).collect()
}

fn select(row: isize) {
    let last = ROWS.with_borrow(|r| r.len()) as isize - 1;
    if last < 0 {
        return;
    }
    let (_, table) = VIEWS.get();
    let row = row.clamp(0, last);
    unsafe {
        let rows = msg!(class(c"NSIndexSet"), c"indexSetWithIndex:", row as usize => usize; Id);
        msg!(table, c"selectRowIndexes:byExtendingSelection:", rows => Id, false => bool; ());
        msg!(table, c"scrollRowToVisible:", row => isize; ());
    }
}

fn finish(action: Action) {
    let row = unsafe { msg!(VIEWS.get().1, c"selectedRow"; isize) };
    let item = usize::try_from(row).ok().and_then(|row| ROWS.with_borrow(|r| r.get(row).copied()));
    if let Some(item) = item {
        DONE.set(Some(Some((item, action))));
    }
}

/// Every key goes through here before the search field sees it.
unsafe extern "C" fn send_event(panel: Id, sel: Sel, event: Id) {
    unsafe {
        const KEY_DOWN: usize = 10;
        const MODIFIERS: usize = 1 << 18 | 1 << 19 | 1 << 20;
        const OPTION: usize = 1 << 19;
        let (field, table) = VIEWS.get();
        if msg!(event, c"type"; usize) == KEY_DOWN {
            let row = msg!(table, c"selectedRow"; isize);
            if msg!(event, c"modifierFlags"; usize) & MODIFIERS == OPTION {
                // The letter on the key, and not the sign that Option makes of it.
                let key = string(msg!(event, c"charactersIgnoringModifiers"; Id)).unwrap_or_default().to_lowercase();
                match key.as_str() {
                    "i" => return finish(Action::User),
                    "m" => return finish(Action::Password),
                    "c" => return finish(Action::Totp),
                    _ => {}
                }
            }
            match msg!(event, c"keyCode"; u16) {
                36 | 76 => return finish(Action::Both),
                53 => return DONE.set(Some(None)),
                125 => return select(row + 1),
                126 => return select(row - 1),
                48 => return, // Tab: the keyboard stays in the search field
                _ => {}
            }
        }
        let parent = Super(panel, class(c"NSPanel"));
        transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(*const Super, Sel, Id)>(objc_msgSendSuper)(&parent, sel, event);

        let search = string(msg!(field, c"stringValue"; Id)).unwrap_or_default();
        if SEARCH.with_borrow(|s| *s != search) {
            let rows = ITEMS.with_borrow(|items| matching(items, &search));
            ROWS.set(rows);
            SEARCH.set(search);
            msg!(table, c"reloadData"; ());
            select(0);
        }
    }
}

/// A click elsewhere closes the menu.
unsafe extern "C" fn resign_key(panel: Id, sel: Sel) {
    if DONE.get().is_none() {
        DONE.set(Some(None));
    }
    let parent = Super(panel, class(c"NSPanel"));
    unsafe { transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(*const Super, Sel)>(objc_msgSendSuper)(&parent, sel) }
}

unsafe extern "C" fn clicked(_: Id, _: Sel, _: Id) {
    finish(Action::Both);
}

unsafe extern "C" fn row_count(_: Id, _: Sel, _: Id) -> isize {
    ROWS.with_borrow(|r| r.len()) as isize
}

unsafe extern "C" fn row_text(_: Id, _: Sel, _: Id, _: Id, row: isize) -> Id {
    let item = ROWS.with_borrow(|r| r.get(row as usize).copied());
    let label = item.and_then(|i| ITEMS.with_borrow(|items| items.get(i).cloned())).unwrap_or_default();
    let label = cf(&label);
    unsafe { msg!(msg!(label.0, c"retain"; Id), c"autorelease"; Id) }
}

fn panel_class() -> Id {
    unsafe {
        let name = c"WaywardenPanel";
        let known = class(name);
        if !known.is_null() {
            return known;
        }
        let new = objc_allocateClassPair(class(c"NSPanel"), name.as_ptr(), 0);
        let add = |sel: &CStr, code, types: &CStr| {
            assert!(class_addMethod(new, sel_registerName(sel.as_ptr()), code, types.as_ptr()), "{sel:?}");
        };
        add(c"sendEvent:", transmute::<unsafe extern "C" fn(Id, Sel, Id), _>(send_event), c"v@:@");
        add(c"resignKeyWindow", transmute::<unsafe extern "C" fn(Id, Sel), _>(resign_key), c"v@:");
        add(c"rowClicked:", transmute::<unsafe extern "C" fn(Id, Sel, Id), _>(clicked), c"v@:@");
        add(c"numberOfRowsInTableView:", transmute::<unsafe extern "C" fn(Id, Sel, Id) -> isize, _>(row_count), c"q@:@");
        add(
            c"tableView:objectValueForTableColumn:row:",
            transmute::<unsafe extern "C" fn(Id, Sel, Id, Id, isize) -> Id, _>(row_text),
            c"@@:@@q",
        );
        objc_registerClassPair(new);
        new
    }
}

/// Handles what macOS sends to this program, for at most this long.
pub fn pump(time: Duration) {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let app = msg!(class(c"NSApplication"), c"sharedApplication"; Id);
        let soon = msg!(class(c"NSDate"), c"dateWithTimeIntervalSinceNow:", time.as_secs_f64() => f64; Id);
        let event = msg!(app, c"nextEventMatchingMask:untilDate:inMode:dequeue:",
            usize::MAX => usize, soon => Id, NSDefaultRunLoopMode => Id, true => bool; Id);
        if !event.is_null() {
            msg!(app, c"sendEvent:", event => Id; ());
        }
        objc_autoreleasePoolPop(pool);
    }
}

/// Whether this program is the active one.
pub fn active() -> bool {
    unsafe { msg!(msg!(class(c"NSApplication"), c"sharedApplication"; Id), c"isActive"; bool) }
}

/// Prepares this program to show windows, without an icon in the Dock.
pub fn start() {
    unsafe {
        let app = msg!(class(c"NSApplication"), c"sharedApplication"; Id);
        msg!(app, c"setActivationPolicy:", 1 => isize; bool);
        msg!(app, c"finishLaunching"; ());
    }
}

/// Ends the current `pump`.
pub fn wake() {
    const APPLICATION_DEFINED: usize = 15;
    unsafe {
        let event = msg!(class(c"NSEvent"),
            c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:",
            APPLICATION_DEFINED => usize, Point(0., 0.) => Point, 0 => usize, 0. => f64, 0 => isize, null() => Id,
            0 => i16, 0 => isize, 0 => isize; Id);
        let app = msg!(class(c"NSApplication"), c"sharedApplication"; Id);
        msg!(app, c"postEvent:atStart:", event => Id, true => bool; ());
    }
}

/// Makes the panel, hidden. Returns it with its message.
fn make_panel() -> (Id, Id) {
    unsafe {
        let panel = msg!(panel_class(), c"alloc"; Id);
        // 1: title bar, 128: does not activate its program. 2: buffered.
        let panel = msg!(panel, c"initWithContentRect:styleMask:backing:defer:",
            Rect(0., 0., 640., 380.) => Rect, 1 | 128 => usize, 2 => usize, false => bool; Id);
        msg!(panel, c"setTitle:", cf("waywarden").0 => Id; ());
        msg!(panel, c"setReleasedWhenClosed:", false => bool; ());
        msg!(panel, c"setHidesOnDeactivate:", false => bool; ());
        msg!(panel, c"setLevel:", 8 => isize; ()); // above ordinary windows
        msg!(panel, c"setCollectionBehavior:", 1 | 256 => usize; ()); // on every space, also over a full screen
        let content = msg!(panel, c"contentView"; Id);

        // Wraps: the end of a long host name must stay in sight.
        let label = msg!(class(c"NSTextField"), c"wrappingLabelWithString:", cf("").0 => Id; Id);
        msg!(label, c"setFrame:", Rect(16., 308., 608., 64.) => Rect; ());
        msg!(content, c"addSubview:", label => Id; ());

        let field = msg!(class(c"NSTextField"), c"textFieldWithString:", cf("").0 => Id; Id);
        msg!(field, c"setFrame:", Rect(16., 274., 608., 26.) => Rect; ());
        msg!(field, c"setPlaceholderString:", cf("Search").0 => Id; ());
        msg!(content, c"addSubview:", field => Id; ());

        let frame = Rect(16., 16., 608., 246.);
        let table = msg!(msg!(class(c"NSTableView"), c"alloc"; Id), c"initWithFrame:", frame => Rect; Id);
        let column = msg!(msg!(class(c"NSTableColumn"), c"alloc"; Id), c"initWithIdentifier:", cf("login").0 => Id; Id);
        msg!(column, c"setWidth:", 570. => f64; ());
        msg!(column, c"setEditable:", false => bool; ());
        msg!(table, c"addTableColumn:", column => Id; ());
        msg!(table, c"setHeaderView:", null() => Id; ());
        msg!(table, c"setRefusesFirstResponder:", true => bool; ());
        msg!(table, c"setTarget:", panel => Id; ());
        msg!(table, c"setAction:", sel_registerName(c"rowClicked:".as_ptr()) => Sel; ());
        let scroll = msg!(msg!(class(c"NSScrollView"), c"alloc"; Id), c"initWithFrame:", frame => Rect; Id);
        msg!(scroll, c"setHasVerticalScroller:", true => bool; ());
        msg!(scroll, c"setDocumentView:", table => Id; ());
        msg!(content, c"addSubview:", scroll => Id; ());

        VIEWS.set((field, table));
        msg!(table, c"setDataSource:", panel => Id; ());
        (panel, label)
    }
}

/// Shows the logins and returns the chosen index and action, or `None` when cancelled.
pub fn menu(message: &str, items: &[String], _terminal: bool) -> Result<Option<(usize, Action)>, String> {
    ITEMS.set(items.iter().map(|s| s.replace(char::is_control, " ")).collect());
    ROWS.set((0..items.len()).collect());
    SEARCH.set(String::new());
    DONE.set(None);
    let message =
        format!("{message}\nEnter: both · Option+i: username · Option+m: password · Option+c: 2FA code");
    unsafe {
        let pool = objc_autoreleasePoolPush();
        if PANEL.get().0.is_null() {
            PANEL.set(make_panel());
        }
        let ((panel, label), (field, table)) = (PANEL.get(), VIEWS.get());
        let app = msg!(class(c"NSApplication"), c"sharedApplication"; Id);
        msg!(app, c"unhideWithoutActivation"; ()); // hidden when the last menu closed
        msg!(label, c"setStringValue:", cf(&message).0 => Id; ());
        msg!(field, c"setStringValue:", cf("").0 => Id; ());
        msg!(table, c"reloadData"; ());
        select(0);
        msg!(panel, c"center"; ());
        msg!(panel, c"makeKeyAndOrderFront:", null() => Id; ());
        msg!(panel, c"makeFirstResponder:", field => Id; bool);
        while DONE.get().is_none() {
            pump(Duration::from_millis(100));
        }
        msg!(panel, c"orderOut:", null() => Id; ());
        // Without this, this program can stay the active one, and get the keys meant for the browser.
        msg!(app, c"hide:", null() => Id; ());
        objc_autoreleasePoolPop(pool);
    }
    ITEMS.take();
    Ok(DONE.take().flatten())
}

#[test]
fn search() {
    let items = ["GitHub — alice".to_string(), "Élan — bob".into(), "GitLab — bob".into()];
    assert_eq!(matching(&items, ""), [0, 1, 2]);
    assert_eq!(matching(&items, "git BOB"), [2]);
    assert_eq!(matching(&items, "élan"), [1]);
    assert!(matching(&items, "nothing").is_empty());
}
