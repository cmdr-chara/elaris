# SPDX-License-Identifier: GPL-3.0-only
"""Observe TLS handshakes from concurrent native sessions against a disposable CA."""
import base64
import os
import ssl
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        if not self.path.startswith("/privacy/"):
            self.send_error(404)
            return
        owner = self.path.split("/")[2]
        previous = getattr(self, "owner", owner)
        self.owner = owner
        resumed = self.connection.session_reused
        print(self.path, self.client_address, "resumed", resumed, flush=True)
        if previous != owner or self.connection.getpeercert():
            self.send_error(403)
            return
        action = self.path.split("/")[-1]
        if action == "keep" and resumed:
            self.send_error(403)
            return
        if action == owner:
            body = b"""<!doctype html><link rel="icon" href="data:,"><script>
            (async () => {
                const read = async step => (await fetch(location.pathname + "/" + step)).text();
                const first = await read("keep");
                const second = await read("close");
                const next = await read("again");
                document.title = first === second && first !== next ? "reused" : "unexpected";
            })();
            </script>"""
            if resumed:
                body = b"<title>unexpected resumed first connection</title>"
        else:
            body = str(self.client_address[1]).encode()
            if action == "again":
                self.server.resumptions[owner] = resumed
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        if action == "close":
            self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)


class Proxy(BaseHTTPRequestHandler):
    # Never forward. This fixture is the only server for the reserved .invalid origin.
    def do_GET(self):
        expected = "Basic " + base64.b64encode(b"fixture:shared").decode()
        if self.headers.get("Proxy-Authorization") != expected or "Authorization" in self.headers:
            self.send_error(403)
            return
        if self.path == "http://identity.invalid/challenge":
            self.server.challenges += 1
            self.send_response(407)
            self.send_header("Proxy-Authenticate", 'Basic realm="fixture"')
            self.end_headers()
            return
        if self.path not in ("http://identity.invalid/privacy/alpha", "http://identity.invalid/privacy/beta"):
            self.send_error(404)
            return
        if "Cookie" in self.headers:
            self.send_error(403)
            return
        # One of two fixed values, chosen here rather than copied from the request.
        owner = "alpha" if self.path.endswith("/alpha") else "beta"
        body = b"""<!doctype html><link rel="icon" href="data:,"><script>
            fetch("/challenge").then(r => {
                if (r.status === 407) document.title = "proxy:" + document.cookie.split("=")[1];
            }).catch(e => document.title = e.name);
            </script>"""
        self.send_response(200)
        self.send_header("Set-Cookie", f"owner={owner}; Path=/")
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def main():
    binary, resources = sys.argv[1:]
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory).resolve()
        cert = root / "ca.pem"
        key = root / "key.pem"
        config = root / "openssl.cnf"
        config.write_text("""[req]
prompt=no
distinguished_name=dn
x509_extensions=extensions
[dn]
CN=localhost
[extensions]
subjectAltName=IP:127.0.0.1
basicConstraints=critical,CA:TRUE
""")
        subprocess.run(["openssl", "req", "-newkey", "rsa:2048", "-nodes", "-x509",
                        "-config", config, "-days", "1", "-keyout", key, "-out", cert], check=True)
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.minimum_version = ssl.TLSVersion.TLSv1_3
        context.load_cert_chain(cert, key)
        context.load_verify_locations(cafile=str(cert))
        context.verify_mode = ssl.CERT_OPTIONAL
        env = {k: v for k, v in os.environ.items() if not k.lower().endswith("_proxy")}
        env.pop("ELARIS_TEST_CA", None)
        with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            server.resumptions = {}
            server.socket = context.wrap_socket(server.socket, server_side=True)
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                subprocess.run([binary, resources, root / "profile",
                                f"https://127.0.0.1:{server.server_port}", "tls"],
                               env=dict(env, ELARIS_TEST_CA=str(cert)), check=True)
            finally:
                server.shutdown()
            if server.resumptions != {"alpha": True, "beta": True}:
                raise RuntimeError(f"missing TLS resumption control: {server.resumptions}")

        with ThreadingHTTPServer(("127.0.0.1", 0), Proxy) as server:
            server.challenges = 0
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                subprocess.run([binary, resources, root / "proxy", "http://identity.invalid", "proxy"],
                               env=dict(env, http_proxy=f"http://fixture:shared@127.0.0.1:{server.server_port}"),
                               check=True)
            finally:
                server.shutdown()
            if server.challenges != 2:
                raise RuntimeError(f"unexpected proxy challenge count: {server.challenges}")


if __name__ == "__main__":
    main()
