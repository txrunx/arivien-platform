"""Gives the webcam of a Windows PC to Frigate, for tests without a real network camera.

    python scripts/webcam.py            starts it, stop with Ctrl+C
    python scripts/webcam.py --check    one picture: size and brightness, nothing is stored

Needs on Windows: pip install opencv-python. Docker runs in WSL (Ubuntu).

How: Windows reads the camera and pipes the pictures into a second copy of this file inside
WSL. That copy serves them at http://webcam:8090/webcam to containers only. No port is
opened on Windows and no firewall rule is needed. The camera is on only while Frigate reads.
"""
import argparse, http.server, os, struct, subprocess, sys, threading, time

ap = argparse.ArgumentParser()
ap.add_argument("--camera", type=int, default=0)
ap.add_argument("--distro", default="Ubuntu")
ap.add_argument("--check", action="store_true")
ap.add_argument("--relay", action="store_true", help=argparse.SUPPRESS)
args = ap.parse_args()
SIZE, FPS, PORT = (1280, 720), 10, 8090


# ---- inside WSL ----
def relay():
    new, state = threading.Condition(), {"jpeg": None, "number": 0, "viewers": 0}

    def viewers(change):
        with new:
            state["viewers"] += change
            sys.stdout.write("on\n" if state["viewers"] else "off\n")
            sys.stdout.flush()

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path != "/webcam":
                return self.send_error(404)
            self.send_response(200)
            self.send_header("Content-Type", "multipart/x-mixed-replace; boundary=frame")
            self.end_headers()
            seen = state["number"]
            viewers(1)
            try:
                while True:
                    with new:
                        if not new.wait_for(lambda: state["number"] > seen, timeout=20):
                            break
                        jpeg, seen = state["jpeg"], state["number"]
                    self.wfile.write(b"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: %d\r\n\r\n%s\r\n" % (len(jpeg), jpeg))
            except OSError:
                pass
            finally:
                viewers(-1)

        def log_message(self, *_):
            pass

    out = subprocess.run(["ip", "-4", "-o", "addr", "show", "docker0"], capture_output=True, text=True).stdout
    address = out.split("inet ")[1].split("/")[0]  # Docker's own bridge: not the PC, not the network
    server = http.server.ThreadingHTTPServer((address, PORT), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    print("ready", flush=True)
    while len(head := sys.stdin.buffer.read(4)) == 4:
        jpeg = sys.stdin.buffer.read(struct.unpack("<I", head)[0])
        with new:
            state["jpeg"], state["number"] = jpeg, state["number"] + 1
            new.notify_all()
    os._exit(0)  # Windows has gone


if args.relay:
    relay()

# ---- on Windows ----
import cv2


def open_camera():
    cam = cv2.VideoCapture(args.camera, cv2.CAP_DSHOW)
    cam.set(cv2.CAP_PROP_FOURCC, cv2.VideoWriter_fourcc(*"MJPG"))
    cam.set(cv2.CAP_PROP_FRAME_WIDTH, SIZE[0])
    cam.set(cv2.CAP_PROP_FRAME_HEIGHT, SIZE[1])
    return cam


if args.check:
    cam = open_camera()
    for _ in range(15):  # the first pictures of a webcam are dark
        ok, frame = cam.read()
    cam.release()
    raise SystemExit(f"works: {frame.shape[1]}x{frame.shape[0]}, brightness {frame.mean():.0f} of 255" if ok else "no picture: is another program using the camera?")

file = os.path.abspath(__file__).replace("\\", "/")
file = f"/mnt/{file[0].lower()}{file[2:]}"
linux = subprocess.Popen(["wsl.exe", "-d", args.distro, "-u", "root", "--", "python3", "-B", file, "--relay"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
wanted = threading.Event()


def listen():
    for line in linux.stdout:
        word = line.decode(errors="replace").strip()
        if word == "ready":
            print("waiting for Frigate", flush=True)
        elif word == "on":
            wanted.set()
        elif word == "off":
            wanted.clear()
    print("the part in WSL has stopped", flush=True)
    os._exit(1)


threading.Thread(target=listen, daemon=True).start()
try:
    while True:
        wanted.wait()
        cam = open_camera()
        print("camera on" if cam.isOpened() else "camera does not open: is another program using it?", flush=True)
        while wanted.is_set():
            started = time.time()
            ok, frame = cam.read()
            if not ok:
                print("camera gives no picture", flush=True)
                break
            ok, jpeg = cv2.imencode(".jpg", cv2.resize(frame, SIZE), [cv2.IMWRITE_JPEG_QUALITY, 80])
            linux.stdin.write(struct.pack("<I", len(jpeg)) + jpeg.tobytes())
            linux.stdin.flush()
            time.sleep(max(0, 1 / FPS - (time.time() - started)))
        cam.release()
        print("camera off", flush=True)
        time.sleep(2)
except (KeyboardInterrupt, OSError):
    linux.kill()
