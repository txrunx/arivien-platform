"""Gives the webcam of this computer to Frigate, for tests without a real network camera.
Works on Linux, and on Windows with Docker in WSL.

    python scripts/webcam.py            starts it, stop with Ctrl+C
    python scripts/webcam.py --check    one picture: size and brightness, nothing is stored

Needs: pip install opencv-python (on Debian and Ubuntu also: apt install python3-opencv)

It serves the pictures at http://webcam:8090/webcam to containers only, on Docker's own
bridge. No port is open to the network. The camera is on only while Frigate reads.
On Linux this program does all of it. On Windows it reads the camera and pipes the pictures
into a second copy of this file inside WSL, so no firewall rule is needed there.
"""
import argparse, http.server, os, struct, subprocess, sys, threading, time

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("--camera", default="0", help="number of the camera, a device such as /dev/video2, or a video file")
ap.add_argument("--distro", default="Ubuntu", help="Windows only: the WSL system that runs Docker")
ap.add_argument("--address", help="where to serve, if not on Docker's bridge docker0")
ap.add_argument("--check", action="store_true", help="take one picture and stop")
ap.add_argument("--relay", action="store_true", help=argparse.SUPPRESS)
args = ap.parse_args()
SIZE, FPS, PORT = (1280, 720), 10, 8090
WINDOWS = sys.platform == "win32"


# ---- the pictures for Frigate ----
def bridge():
    """Docker's own bridge: not this computer's network."""
    if args.address:
        return args.address
    ways = (["ip", "-4", "-o", "addr", "show", "docker0"], ["docker", "network", "inspect", "bridge", "-f", "inet {{(index .IPAM.Config 0).Gateway}}/"])
    for way in ways:
        try:
            out = subprocess.run(way, capture_output=True, text=True).stdout
        except FileNotFoundError:
            continue
        if "inet " in out:
            return out.split("inet ")[1].split("/")[0]
    raise SystemExit("There is no bridge docker0. Does Docker run on this computer? Another address: --address 172.17.0.1")


def serve(watched):
    """watched(True) when somebody begins to look, watched(False) after the last one. Gives back a function that takes pictures."""
    new, state = threading.Condition(), {"jpeg": None, "number": 0, "viewers": 0}

    def viewers(change):
        with new:
            state["viewers"] += change
            watched(state["viewers"] > 0)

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

    address = bridge()
    try:
        server = http.server.ThreadingHTTPServer((address, PORT), Handler)
    except OSError as e:
        raise SystemExit(f"cannot serve at {address}:{PORT}: {e.strerror}. Does this program run twice?")
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()

    def show(jpeg):
        with new:
            state["jpeg"], state["number"] = jpeg, state["number"] + 1
            new.notify_all()

    return show


# ---- the second copy, inside WSL ----
def relay():
    show = serve(lambda on: print("on" if on else "off", flush=True))
    print("ready", flush=True)
    while len(head := sys.stdin.buffer.read(4)) == 4:
        show(sys.stdin.buffer.read(struct.unpack("<I", head)[0]))
    os._exit(0)  # Windows has gone


if args.relay:
    relay()

# ---- the camera ----
try:
    import cv2
except ImportError:
    raise SystemExit("Python has no OpenCV yet: pip install opencv-python   (Debian and Ubuntu: apt install python3-opencv)")

FILE = os.path.isfile(args.camera)


def open_camera():
    if FILE:
        return cv2.VideoCapture(args.camera)
    which = int(args.camera) if args.camera.isdigit() else args.camera
    cam = cv2.VideoCapture(which, cv2.CAP_DSHOW if WINDOWS else cv2.CAP_V4L2)
    cam.set(cv2.CAP_PROP_FOURCC, cv2.VideoWriter_fourcc(*"MJPG"))
    cam.set(cv2.CAP_PROP_FRAME_WIDTH, SIZE[0])
    cam.set(cv2.CAP_PROP_FRAME_HEIGHT, SIZE[1])
    return cam


def why():
    if WINDOWS:
        return "is another program using the camera?"
    if "microsoft" in os.uname().release.lower():
        return "WSL has no webcam. Run this file with the Python of Windows."
    device = f"/dev/video{args.camera}" if args.camera.isdigit() else args.camera
    if not os.path.exists(device):
        return f"there is no {device}. Which are there? ls /dev/video*"
    if not os.access(device, os.R_OK):
        return f"you may not read {device}: sudo usermod -aG video $USER, then sign in again"
    return "is another program using the camera?"


if args.check:
    cam = open_camera()
    for _ in range(15):  # the first pictures of a webcam are dark
        ok, frame = cam.read()
    cam.release()
    raise SystemExit(print(f"works: {frame.shape[1]}x{frame.shape[0]}, brightness {frame.mean():.0f} of 255") if ok else f"no picture: {why()}")

wanted = threading.Event()


def watched(on):
    (wanted.set if on else wanted.clear)()


def through_wsl():
    file = os.path.abspath(__file__).replace("\\", "/")
    file = f"/mnt/{file[0].lower()}{file[2:]}"
    linux = subprocess.Popen(["wsl.exe", "-d", args.distro, "-u", "root", "--", "python3", "-B", file, "--relay"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def listen():
        for line in linux.stdout:
            word = line.decode(errors="replace").strip()
            if word == "ready":
                print("waiting for Frigate", flush=True)
            elif word in ("on", "off"):
                watched(word == "on")
        print("the part in WSL has stopped", flush=True)
        os._exit(1)

    def show(jpeg):
        linux.stdin.write(struct.pack("<I", len(jpeg)) + jpeg)
        linux.stdin.flush()

    threading.Thread(target=listen, daemon=True).start()
    return show, linux.kill


if WINDOWS:
    show, stop = through_wsl()
else:
    show, stop = serve(watched), lambda: None
    print("waiting for Frigate", flush=True)
try:
    while True:
        wanted.wait()
        cam = open_camera()
        print("camera on" if cam.isOpened() else f"camera does not open: {why()}", flush=True)
        while wanted.is_set():
            started = time.time()
            ok, frame = cam.read()
            if not ok:
                print("the video starts again" if FILE else "camera gives no picture", flush=True)
                break
            ok, jpeg = cv2.imencode(".jpg", cv2.resize(frame, SIZE), [cv2.IMWRITE_JPEG_QUALITY, 80])
            show(jpeg.tobytes())
            time.sleep(max(0, 1 / FPS - (time.time() - started)))
        else:
            print("camera off", flush=True)
        cam.release()
        time.sleep(0.1 if FILE else 2)
except (KeyboardInterrupt, OSError):
    stop()
