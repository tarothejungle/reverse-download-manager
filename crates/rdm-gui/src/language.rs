use std::path::Path;

const FILE: &str = "ui-language.txt";

// The GUI and its workers share one language. Parallel GUI tests each own a window.
#[cfg(not(test))]
static ENGLISH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
thread_local! { static ENGLISH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

pub fn english() -> bool {
    #[cfg(not(test))]
    return ENGLISH.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    ENGLISH.get()
}

fn apply(english: bool) {
    #[cfg(not(test))]
    ENGLISH.store(english, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    ENGLISH.set(english);
}

pub fn load(dir: &Path) {
    apply(std::fs::read_to_string(dir.join(FILE)).is_ok_and(|s| s.trim() == "en"));
}

pub fn save(dir: &Path, english: bool) -> std::io::Result<()> {
    std::fs::write(dir.join(FILE), if english { "en" } else { "id" })?;
    apply(english);
    Ok(())
}

pub fn tr(id: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { id }
}

// Keep both format strings checked by the compiler, including named arguments.
macro_rules! tr_format {
    ($id:literal, $en:literal $($args:tt)*) => {
        if $crate::language::english() {
            format!($en $($args)*)
        } else {
            format!($id $($args)*)
        }
    };
}
