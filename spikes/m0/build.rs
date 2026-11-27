fn main() {
    // screencapturekit의 Swift 연결부가 실행 시 Swift 런타임을 찾도록 한다.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}
