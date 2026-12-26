use minigrep::{execute, RunEnv};
use std::io::{self, IsTerminal};
use std::{env, process};

fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();

    let code = execute(
        env::args(),
        RunEnv {
            stdin: stdin.lock(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            stdin_is_tty: io::stdin().is_terminal(),
            stdout_is_tty: io::stdout().is_terminal(),
        },
    );
    process::exit(code);
}
