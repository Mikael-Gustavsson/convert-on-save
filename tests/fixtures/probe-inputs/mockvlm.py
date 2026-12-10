import json, http.server, re
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        n = int(self.headers.get('content-length', 0)); body = json.loads(self.rfile.read(n))
        s = json.dumps(body, ensure_ascii=False)
        s = re.sub(r'base64,[A-Za-z0-9+/=]{40,}', lambda m: 'base64,<%d chars>' % len(m.group(0)), s)
        print('PATH', self.path, 'AUTH', self.headers.get('authorization'), flush=True); print('BODY', s, flush=True)
        txt = '<doclang><section_header_level_1><loc_50><loc_40><loc_400><loc_60>Sida ett: Inledning</section_header_level_1><text><loc_50><loc_80><loc_450><loc_120>Göteborgs hamn är Nordens största.</text></doclang>'
        out = {"id":"x","object":"chat.completion","created":0,"model":body.get("model"),"choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant","content":txt}}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}
        b = json.dumps(out).encode(); self.send_response(200); self.send_header('content-type','application/json'); self.send_header('content-length',str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_GET(self):
        b=b'{"data":[{"id":"ibm-granite/granite-docling-v2-500m"}]}'; self.send_response(200); self.send_header('content-length',str(len(b))); self.end_headers(); self.wfile.write(b)
http.server.ThreadingHTTPServer(('0.0.0.0', 8000), H).serve_forever()
