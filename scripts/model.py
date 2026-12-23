"""Starts a model of llama.cpp on a Windows PC and gives it to the containers in WSL.

    python scripts/model.py --server llama-server.exe --model model.gguf --eyes mmproj.gguf

Stop with Ctrl+C. Then use compose.agent.yml. On Linux you do not need this file: start
llama-server, vLLM or Ollama and set MODEL_HOST and MODEL_PORT in .env.

How: the model listens on this PC only. A second copy of this file inside WSL takes the
questions of the containers and pipes them here. No port is opened to the network.
"""
import argparse, http.server, os, pathlib, struct, subprocess, sys, threading, time, urllib.error, urllib.request

ap = argparse.ArgumentParser()
ap.add_argument("--server", help="llama-server.exe")
ap.add_argument("--model", help="the .gguf file of the model")
ap.add_argument("--eyes", help="its mmproj .gguf file, when it can see pictures")
ap.add_argument("--gpu-layers", type=int, default=99, help="0 = processor only")
ap.add_argument("--context", type=int, default=8192)
ap.add_argument("--port", type=int, default=9931)
ap.add_argument("--distro", default="Ubuntu")
ap.add_argument("--relay", action="store_true", help=argparse.SUPPRESS)
args = ap.parse_args()
PATH, LONGEST = "/v1/chat/completions", 16 << 20


def read(pipe, n):
    data = pipe.read(n)
    if len(data) < n:
        os._exit(0)  # the other side has gone
    return data


# ---- inside WSL ----
def relay():
    waiting, lock, last = {}, threading.Lock(), [0]

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            size = int(self.headers.get("Content-Length") or 0)
            if self.path != PATH or not 0 < size <= LONGEST:
                return self.send_error(404)
            body, key, box = self.rfile.read(size), (self.headers.get("Authorization") or "").encode(), [threading.Event(), 504, b""]
            with lock:
                last[0] += 1
                number = last[0]
                waiting[number] = box
                sys.stdout.buffer.write(struct.pack("<III", number, len(key), len(body)) + key + body)
                sys.stdout.buffer.flush()
            box[0].wait(180)
            waiting.pop(number, None)
            self.send_response(box[1])
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(box[2])))
            self.end_headers()
            self.wfile.write(box[2])

        def log_message(self, *_):
            pass

    out = subprocess.run(["ip", "-4", "-o", "addr", "show", "docker0"], capture_output=True, text=True).stdout
    address = out.split("inet ")[1].split("/")[0]  # Docker's own bridge: not the PC, not the network
    server = http.server.ThreadingHTTPServer((address, args.port), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    while True:
        number, status, size = struct.unpack("<III", read(sys.stdin.buffer, 12))
        body = read(sys.stdin.buffer, size)
        if box := waiting.get(number):
            box[1:] = [status, body]
            box[0].set()


if args.relay:
    relay()

# ---- on Windows ----
if not (args.server and args.model):
    ap.error("--server and --model are needed")
key = (pathlib.Path(__file__).parent.parent / "secrets" / "model_key").read_text().strip()
command = [args.server, "-m", args.model, "--host", "127.0.0.1", "--port", str(args.port), "-ngl", str(args.gpu_layers), "-c", str(args.context), "-np", "1"]
model = subprocess.Popen(command + (["--mmproj", args.eyes] if args.eyes else []), env={**os.environ, "LLAMA_API_KEY": key}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
base = f"http://127.0.0.1:{args.port}"
try:
    for _ in range(120):
        if model.poll() is not None:
            raise SystemExit("The model server stopped at once. Start it by hand to see why.")
        try:
            urllib.request.urlopen(base + "/health", timeout=2)
            break
        except OSError:
            time.sleep(1)
    else:
        raise SystemExit("The model was not ready after two minutes.")
    here = subprocess.run(["wsl.exe", "-d", args.distro, "wslpath", "-a", str(pathlib.Path(__file__).resolve()).replace("\\", "/")], capture_output=True, text=True).stdout.strip()
    pipe = subprocess.Popen(["wsl.exe", "-d", args.distro, "python3", here, "--relay", "--port", str(args.port)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    lock = threading.Lock()

    def answer(number, authorization, body):
        request = urllib.request.Request(base + PATH, body, {"Content-Type": "application/json", "Authorization": authorization.decode()})
        started = time.time()
        try:
            with urllib.request.urlopen(request, timeout=170) as r:
                status, out = r.status, r.read()
        except urllib.error.HTTPError as e:
            status, out = e.code, e.read()
        except OSError:
            status, out = 502, b"{}"
        print(f"{time.strftime('%H:%M:%S')}  {len(body)} bytes asked, status {status}, {time.time() - started:.1f} s", flush=True)
        with lock:
            pipe.stdin.write(struct.pack("<III", number, status, len(out)) + out)
            pipe.stdin.flush()

    print("The model is ready. Stop with Ctrl+C.", flush=True)
    while len(head := pipe.stdout.read(12)) == 12:
        number, k, n = struct.unpack("<III", head)
        threading.Thread(target=answer, args=(number, pipe.stdout.read(k), pipe.stdout.read(n)), daemon=True).start()
    raise SystemExit("WSL has gone.")
except KeyboardInterrupt:
    pass
finally:
    model.terminate()
