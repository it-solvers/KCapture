#!/usr/bin/env python3
"""가상 컴퓨터에 시험 프로그램을 건네고 결과를 받는 작은 서버.

사용법: python3 serve.py <가상 네트워크의 맥 주소> <시험 프로그램> <결과 폴더>
주어진 주소에서만 듣고, 같은 대역(앞의 세 자리)의 접속만 받는다. 시험이 끝나면 끈다.
"""
import http.server
import pathlib
import re
import sys
import urllib.parse

LIMIT = 100 * 1024 * 1024
address, program, results = sys.argv[1], pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3])
network = address.rsplit(".", 1)[0] + "."


class Handler(http.server.BaseHTTPRequestHandler):
    def parse_request(self):
        # 윈도우 쪽은 한글 이름을 UTF-8 그대로 보낸다. 표준 서버는 그 바이트 일부를 띄어쓰기로
        # 보고 요청 줄을 쪼개므로, 먼저 ASCII가 아닌 바이트를 %XX로 바꾼다.
        printable = bytes(range(32, 127)) + b"\r\n"
        self.raw_requestline = urllib.parse.quote_from_bytes(self.raw_requestline, safe=printable).encode()
        return super().parse_request()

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
        length = int(self.headers.get("Content-Length", "0"))
        if not 0 <= length <= LIMIT:
            return self.send_error(413)
        # 거절하더라도 내용을 먼저 받아야 윈도우 쪽에서 연결 끊김 대신 이유를 본다.
        data = self.rfile.read(length)
        path = urllib.parse.unquote(self.path)
        match = re.fullmatch(r"/result/([\w.-]{1,80})", path)
        if not match or match.group(1).startswith("."):
            return self.send_error(400)
        results.mkdir(parents=True, exist_ok=True)
        (results / match.group(1)).write_bytes(data)
        self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()


# 윈도우 쪽이 파일 이름을 보내는 대로 하나씩 처리한다.
http.server.ThreadingHTTPServer((address, 8765), Handler).serve_forever()
