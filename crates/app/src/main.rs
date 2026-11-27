//! K캡처 실행 파일. 명령줄에서 스크린샷과 영역 선택 화면을 제공한다.

mod cli;
mod select;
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
