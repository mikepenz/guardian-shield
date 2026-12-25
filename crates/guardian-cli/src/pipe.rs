//! A `println!` that does not panic when whoever reads the output has gone, as in `guardian status | head -1`.
//!
//! Loaded first with `#[macro_use]`, so every module of the program prints through it.

/// Prints a line, or ends the program quietly when the reader is gone.
macro_rules! println {
    () => { println!("") };
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if let Err(e) = writeln!(std::io::stdout().lock(), $($arg)*) {
            crate::pipe::give_up(&e);
        }
    }};
}

/// What the program does when it cannot write: the exit code, and what to tell. A reader that left is no error.
fn outcome(e: &std::io::Error) -> (i32, Option<String>) {
    match e.kind() {
        std::io::ErrorKind::BrokenPipe => (0, None),
        _ => (1, Some(format!("guardian: cannot write the answer: {e}"))),
    }
}

pub fn give_up(e: &std::io::Error) -> ! {
    let (code, say) = outcome(e);
    if let Some(say) = say {
        // Not `eprintln!`: if that fails as well, there is nobody left to tell.
        let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("{say}\n").as_bytes());
    }
    std::process::exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn a_reader_that_left_is_no_error() {
        assert_eq!(outcome(&Error::from(ErrorKind::BrokenPipe)), (0, None));
    }

    #[test]
    fn other_failures_are_told() {
        let (code, say) = outcome(&Error::other("disk full"));
        assert_eq!(code, 1);
        assert!(say.is_some_and(|s| s.contains("disk full")));
    }
}
