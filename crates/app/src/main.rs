//! K캡처 실행 파일. 지금은 명령줄에서 모니터 목록과 스크린샷을 제공한다.

mod cli;
mod shot;

use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let command = cli::parse(std::env::args_os().skip(1))?;
    shot::execute(command)
}
