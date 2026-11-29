#!/usr/bin/env python3
"""가상 컴퓨터에 시험 프로그램을 건네고 결과를 받는 작은 서버.

사용법: python3 serve.py <가상 네트워크의 맥 주소> <시험 프로그램> <결과 폴더>
주어진 주소에서만 듣고, 같은 대역(앞의 세 자리)의 접속만 받는다. 시험이 끝나면 끈다.
"""
import http.server
import pathlib
import re
import sys

LIMIT = 100 * 1024 * 1024
address, program, results = sys.argv[1], pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3])
network = address.rsplit(".", 1)[0] + "."


class Handler(http.server.BaseHTTPRequestHandler):
    def allowed(self):
        if self.client_address[0].startswith(network):
            return True
        self.send_error(403)
        return False

    def do_GET(self):
        if not self.allowed():
            return
        if self.path != "/w":
            return self.send_error(404)
        data = program.read_bytes()
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_PUT(self):
        if not self.allowed():
            return
        match = re.fullmatch(r"/result/([A-Za-z0-9_.-]{1,80})", self.path)
        length = int(self.headers.get("Content-Length", "0"))
        if not match or match.group(1).startswith(".") or not 0 <= length <= LIMIT:
            return self.send_error(400)
        results.mkdir(parents=True, exist_ok=True)
        (results / match.group(1)).write_bytes(self.rfile.read(length))
        self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()


# 윈도우 쪽이 파일 이름을 보내는 대로 하나씩 처리한다.
http.server.ThreadingHTTPServer((address, 8765), Handler).serve_forever()
