"""Збирає модуль сканування для Windows: python build.py <папка scanner поруч із Myas.exe>

Потрібні пакети з requirements.txt і встановлений Tesseract 5 (шлях можна задати в TESSERACT_DIR).
Моделі мов завантажуються з github.com/tesseract-ocr/tessdata_fast і звіряються за SHA-256."""
import hashlib, os, shutil, struct, subprocess, sys, tempfile, urllib.request
import pymupdf

H = os.path.dirname(os.path.abspath(__file__))
NAME = "Myas Scanner"
TESS = os.environ.get("TESSERACT_DIR", r"C:\Program Files\Tesseract-OCR")
OUT = os.path.abspath(sys.argv[1])
if os.path.exists(OUT) and os.listdir(OUT):
    sys.exit("Папка не порожня: " + OUT)
W = tempfile.mkdtemp(prefix="myas_scan_")
MODELS = {
    "ukr": "d59e53e2bded32f4445f124b4b00240fcac7e8044c003ab822ccb94f0b3db59b",
    "eng": "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2",
}

td = os.path.join(W, "tessdata")
os.makedirs(td)
for lang, sha in MODELS.items():
    data = urllib.request.urlopen(f"https://github.com/tesseract-ocr/tessdata_fast/raw/4.1.0/{lang}.traineddata", timeout=120).read()
    if hashlib.sha256(data).hexdigest() != sha:
        sys.exit("Модель мови не збігається з очікуваною: " + lang)
    with open(os.path.join(td, lang + ".traineddata"), "wb") as f:
        f.write(data)

svg = b'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="13" fill="#2158c8"/>
<path d="M19 12h18l9 9v31H19z" fill="#fff"/><path d="M37 12l9 9h-9z" fill="#b3c8f2"/>
<path d="M25 28h15M25 35h15" stroke="#2158c8" stroke-width="3"/><path d="M11 43h42" stroke="#f0b03f" stroke-width="4"/></svg>'''
pngs = []
for s in (16, 32, 48, 256):
    pg = pymupdf.open(stream=svg, filetype="svg")[0]
    pngs.append((s, pg.get_pixmap(matrix=pymupdf.Matrix(s / pg.rect.width, s / pg.rect.height), alpha=True).tobytes("png")))
off, head, body = 6 + 16 * len(pngs), struct.pack("<HHH", 0, 1, len(pngs)), b""
for s, b in pngs:
    head += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(b), off + len(body))
    body += b
ico = os.path.join(W, "icon.ico")
with open(ico, "wb") as f:
    f.write(head + body)

t = os.path.join(W, "tesseract")                     # лише сама програма розпізнавання та її бібліотеки
os.makedirs(t)
for f in os.listdir(TESS):
    if f == "tesseract.exe" or f.endswith(".dll"):
        shutil.copy2(os.path.join(TESS, f), t)
args = [sys.executable, "-m", "PyInstaller", "--noconfirm", "--clean", "--windowed", "--onedir", "--name", NAME, "--icon", ico,
        "--distpath", os.path.join(W, "dist"), "--workpath", os.path.join(W, "work"), "--specpath", W,
        "--exclude-module", "tkinter", "--exclude-module", "webview", "--log-level", "ERROR"]
for src, dst in ((td, "tessdata"), (os.path.join(H, "index.html"), ".")):
    args += ["--add-data", src + os.pathsep + dst]
subprocess.run(args + [os.path.join(H, "app.py")], check=True, cwd=H)
new = os.path.join(W, "dist", NAME)
# копіюємо після збірки: інакше PyInstaller кладе бібліотеки Tesseract ще раз поруч
shutil.copytree(t, os.path.join(new, "_internal", "tesseract"))
cv = os.path.join(new, "_internal", "cv2")
for f in os.listdir(cv):
    if f.startswith("opencv_videoio_ffmpeg"):        # відео модуль не читає
        os.remove(os.path.join(cv, f))
for f in ("LICENSE", "README.md"):
    shutil.copy2(os.path.join(H, f), new)
os.makedirs(os.path.dirname(OUT), exist_ok=True)
if os.path.isdir(OUT):
    os.rmdir(OUT)
shutil.move(new, OUT)
shutil.rmtree(W, ignore_errors=True)
print("Готово:", OUT)
