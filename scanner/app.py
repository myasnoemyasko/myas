"""Модуль сканування Myas: читає, називає й розкладає документи. Працює лише на цьому комп'ютері (127.0.0.1)."""
import csv, hashlib, json, mimetypes, os, re, secrets, shutil, sys, threading, time, urllib.parse
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import engine

FROZEN = getattr(sys, "frozen", False)
HERE = os.path.dirname(sys.executable) if FROZEN else engine.HERE
ARGS = dict(a[2:].split("=", 1) for a in sys.argv[1:] if a.startswith("--") and "=" in a)
PORT = int(ARGS.get("port") or os.environ.get("MYAS_SCAN_PORT", "8765"))
DATA = os.environ.get("MYAS_SCAN_DATA") or (os.path.join(HERE, "Дані") if FROZEN else HERE)
SETTINGS = os.path.join(DATA, "settings.json")
TITLE = "Myas · Сканування"
cfg = {"base": os.path.join(os.path.dirname(HERE), "База документів")}
if os.path.exists(SETTINGS):
    try:
        with open(SETTINGS, encoding="utf8") as f:
            cfg.update(json.load(f))
    except ValueError:
        pass
BASE = os.environ.get("MYAS_SCAN_BASE") or cfg["base"]
KDIR = os.path.join(BASE, "01_Контрагенти")
INBOX = os.path.join(DATA, "Вхідні")
LATER = os.path.join(INBOX, "Відкладені")
BOOK = os.path.join(DATA, "contractors.json")
JOURNAL = os.path.join(BASE, "_Журнал застосунку.csv")
STD = ["01_Договори", "02_Рахунки", "03_Видаткові накладні", "04_Акти", "05_ТТН", "06_Податкові накладні"]
TOKEN = secrets.token_urlsafe(24)
MAX = 100 * 1024 * 1024

lock = threading.RLock()
items = {}            # id -> dict
undo_stack = []
hashes = {}           # шлях -> (розмір, mtime, md5)
pool = ThreadPoolExecutor(3)
window = None


def md5(p):
    h = hashlib.md5()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def write_json(path, data):
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf8") as f:
        json.dump(data, f, ensure_ascii=False, indent=1)
    os.replace(tmp, path)


def set_base(p):
    global BASE, KDIR, JOURNAL
    p = os.path.normpath(p)
    if not os.path.isdir(p):
        raise ValueError("Папки не знайдено: " + p)
    if not os.path.isdir(os.path.join(p, "01_Контрагенти")):
        if os.listdir(p):                                    # у чужій папці з файлами нічого не створюємо
            raise ValueError("У цій папці немає «01_Контрагенти». Оберіть папку бази документів або порожню папку, тоді базу буде створено в ній")
        for d in ("01_Контрагенти", "02_Компанія"):
            os.makedirs(os.path.join(p, d))
    BASE, KDIR, JOURNAL = p, os.path.join(p, "01_Контрагенти"), os.path.join(p, "_Журнал застосунку.csv")
    cfg["base"] = p
    write_json(SETTINGS, cfg)
    hashes.clear()
    undo_stack.clear()


def other_dirs():
    """Папки бази поза контрагентами. Ключі та системні не пропонуємо."""
    out = []
    if not os.path.isdir(BASE):
        return out
    for a in sorted(os.listdir(BASE)):
        if not re.match(r"\d\d_", a) or a[:2] in ("01", "05", "99") or not os.path.isdir(os.path.join(BASE, a)):
            continue
        out.append(a)
        out += [a + "/" + b for b in sorted(os.listdir(os.path.join(BASE, a))) if os.path.isdir(os.path.join(BASE, a, b))]
    return out


def load_book():
    if not os.path.isdir(KDIR):
        return {}
    b = json.load(open(BOOK, encoding="utf8")) if os.path.exists(BOOK) else {}
    out = {}
    for d in sorted(os.listdir(KDIR)):
        if os.path.isdir(os.path.join(KDIR, d)):
            m = re.match(r"(\d{8,12})\s", d)
            out[d] = b.get(d) or {"codes": [m[1]] if m else [], "ibans": [], "names": [engine.key(d)]}
    return out


def find_dup(path):
    """Чи є вже такий самий файл у базі."""
    size, h = os.path.getsize(path), None
    for d, _, fs in os.walk(BASE):
        for f in fs:
            p = os.path.join(d, f)
            try:
                st = os.stat(p)
            except OSError:
                continue
            if st.st_size != size:
                continue
            h = h or md5(path)
            c = hashes.get(p)
            if not c or c[:2] != (st.st_size, st.st_mtime):
                c = hashes[p] = (st.st_size, st.st_mtime, md5(p))
            if c[2] == h:
                return os.path.relpath(p, BASE).replace(os.sep, "/")
    return ""


def analyse(iid):
    it = items[iid]
    try:
        text, how = engine.read_text(it["path"])
        d = engine.parse(text, it["orig"])
        m = engine.match(text, it["orig"], load_book())
        best = m[0] if m else None
        gap = best and (len(m) == 1 or best[0] - m[1][0] >= 3)
        sure = list(d["sure"])
        if best and best[0] >= 9 and gap:
            sure.append("contractor")
        cs = engine.codes(text)
        if d["date"] and not "2024-01-01" <= d["date"] <= time.strftime("%Y-%m-%d", time.localtime(time.time() + 86400)):
            sure = [x for x in sure if x != "date"]              # дата з майбутнього або надто давня
        it.update(type=d["type"], number=d["number"], date=d["date"], sure=sure, how=how,
                  contractor=best[1] if best else "", options=[{"name": x[1], "why": x[2]} for x in m[:4]],
                  new_name="" if best else engine.guess_new(text), new_code="" if best or not cs else cs[0],
                  dup=find_dup(it["path"]), status="ready")
    except Exception as e:
        it.update(type="Інше", number="", date="", sure=[], how="помилка", contractor="", options=[], new_name="",
                  new_code="", dup="", status="ready", error="Не вдалося прочитати файл: " + str(e)[:150])


def add(path, orig):
    iid = secrets.token_hex(6)
    with lock:
        items[iid] = {"id": iid, "path": path, "orig": orig, "status": "reading", "at": time.time()}
    pool.submit(analyse, iid)
    return iid


def unique(folder, name):
    stem, ext = os.path.splitext(name)
    p, n = os.path.join(folder, name), 2
    while os.path.exists(p):
        p = os.path.join(folder, f"{stem} ({n}){ext}")
        n += 1
    return p


def journal(*row):
    """Журнал не має зривати збереження: якщо він відкритий в Excel, пишемо в запасний."""
    row = [datetime.now().strftime("%Y-%m-%d %H:%M:%S"), *row]
    for p in (JOURNAL, os.path.join(DATA, "Журнал запасний.csv")):
        try:
            new = not os.path.exists(p)
            with open(p, "a", encoding="utf-8-sig" if new else "utf-8", newline="") as f:
                w = csv.writer(f, delimiter=";")
                if new:
                    w.writerow(["Коли", "Дія", "Стара назва", "Де лежить"])
                w.writerow(row)
            return
        except OSError:
            continue


def new_contractor(code, name):
    code, name = re.sub(r"\D", "", code or ""), engine.nfc(name or "")
    if code and len(code) not in (8, 9, 10, 12):
        raise ValueError("ЄДРПОУ має 8 цифр, а код ФОП має 10")
    name = re.sub(r"\"([^\"]*)\"", r"«\1»", name)
    name = re.sub(r"[\\/:*?\"<>|\x00-\x1f]", " ", name)
    name = re.sub(r"\s+", " ", name).strip(" .")[:110]
    if len(name) < 3:
        raise ValueError("Вкажіть назву контрагента")
    if code:
        for d in load_book():
            if d.startswith(code + " "):
                raise ValueError("Контрагент із таким кодом уже є: " + d)
    folder = (code or "Без ЄДРПОУ") + " " + name
    if os.path.exists(os.path.join(KDIR, folder)):
        raise ValueError("Такий контрагент уже є: " + folder)
    for s in STD:
        os.makedirs(os.path.join(KDIR, folder, s))
    b = json.load(open(BOOK, encoding="utf8")) if os.path.exists(BOOK) else {}
    b[folder] = {"codes": [code] if code else [], "ibans": [], "names": [engine.key(name)]}
    write_json(BOOK, b)
    journal("Новий контрагент", "", "01_Контрагенти/" + folder)
    return folder


class Duplicate(Exception):
    pass


def save(q):
    it = items.get(q.get("id"))
    if not it or it["status"] != "ready":
        raise ValueError("Документ ще не готовий")
    if not os.path.isdir(KDIR):
        raise ValueError("Папка бази недоступна: " + BASE)
    typ, date = q.get("type"), (q.get("date") or "").strip()
    if typ not in engine.TYPES:
        raise ValueError("Оберіть тип документа")
    if date and not re.fullmatch(r"20\d\d-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])", date):
        raise ValueError("Дата має бути у форматі рік-місяць-день")
    ext = os.path.splitext(it["orig"])[1].lower()
    if q.get("other"):                                   # не контрагент: інша папка бази
        if q["other"] not in other_dirs():
            raise ValueError("Оберіть папку зі списку")
        dst_dir, who = os.path.join(BASE, *q["other"].split("/")), ""
    else:
        who = q.get("contractor") or ""
        if who not in load_book():
            raise ValueError("Оберіть контрагента зі списку або створіть нового")
        sub = q.get("folder") or engine.TYPES[typ]
        if sub not in engine.TYPES.values():
            raise ValueError("Оберіть папку зі списку")
        dst_dir = os.path.join(KDIR, who, sub)
    name = re.sub(r"[\\/:*?\"<>|\x00-\x1f]", "-", engine.nfc(q.get("name") or "")).strip(" .")
    if ext and name.lower().endswith(ext):
        name = name[:-len(ext)].strip(" .")
    if re.fullmatch(r"(?i)(con|prn|aux|nul|com\d|lpt\d)", name.split(".")[0]):
        raise ValueError("Windows не дозволяє таку назву файлу")
    name = name + ext if name else engine.file_name(date, typ, engine.norm_num(q.get("number") or ""), who, ext)
    if not q.get("force"):
        dup = find_dup(it["path"])                       # база могла змінитися, поки документ чекав
        if dup:
            raise Duplicate(dup)
    os.makedirs(dst_dir, exist_ok=True)
    dst = unique(dst_dir, name)
    if len(dst) > 255:
        raise ValueError("Задовга назва файлу, скоротіть її")
    h = md5(it["path"])
    shutil.copy2(it["path"], dst)
    if md5(dst) != h:
        os.remove(dst)
        raise ValueError("Файл скопіювався з помилкою, спробуйте ще раз")
    rel = os.path.relpath(dst, BASE).replace(os.sep, "/")
    it.update(status="saved", saved=rel)
    undo_stack.append((it["id"], dst, h))
    journal("Додано", it["orig"], rel)
    try:
        os.remove(it["path"])
    except OSError:
        pass
    return rel


def undo():
    if not undo_stack:
        raise ValueError("Немає що скасовувати")
    iid, dst, h = undo_stack[-1]
    if not os.path.exists(dst) or md5(dst) != h:
        undo_stack.pop()
        raise ValueError("Файл уже змінили або перемістили, скасувати не можна")
    it = items[iid]
    back = unique(INBOX, it["orig"])
    shutil.move(dst, back)
    undo_stack.pop()
    it.update(path=back, status="ready", saved="")
    journal("Скасовано", it["orig"], os.path.relpath(dst, BASE).replace(os.sep, "/"))
    return iid


def public(it):
    return {k: v for k, v in it.items() if k != "path"}


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def out(self, code, body, ctype="application/json; charset=utf-8", extra=()):
        if not isinstance(body, bytes):
            body = json.dumps(body, ensure_ascii=False).encode("utf8")
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        for k, v in extra:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def guard(self, token):
        # лише ця вкладка: чужі сайти не знають ключа й не пройдуть перевірку адреси
        return (self.headers.get("Host") in (f"127.0.0.1:{PORT}", f"localhost:{PORT}")
                and secrets.compare_digest(token or "", TOKEN))

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        q = dict(urllib.parse.parse_qsl(u.query))
        if self.headers.get("Host") not in (f"127.0.0.1:{PORT}", f"localhost:{PORT}"):
            return self.out(403, {"error": "заборонено"})
        if u.path == "/":
            page = open(os.path.join(engine.RES, "index.html"), encoding="utf8").read().replace("__TOKEN__", TOKEN)
            return self.out(200, page.encode("utf8"), "text/html; charset=utf-8", [("X-Frame-Options", "DENY")])
        if u.path == "/alive":
            return self.out(200, {"app": "myas-scanner"})
        if not self.guard(self.headers.get("X-Token") or q.get("t")):
            return self.out(403, {"error": "Оновіть сторінку"})
        if u.path == "/api/state":
            with lock:
                lst = [public(i) for i in sorted(items.values(), key=lambda i: i["at"])]
            return self.out(200, {"items": lst, "contractors": list(load_book()), "types": engine.TYPES,
                                  "base": BASE, "baseOk": os.path.isdir(KDIR), "other": other_dirs(), "undo": bool(undo_stack)})
        if u.path == "/api/file":
            it = items.get(q.get("id"))
            if not it:
                return self.out(404, {"error": "немає"})
            p = it["path"] if it["status"] != "saved" else os.path.join(BASE, it["saved"])
            ct = mimetypes.guess_type(p)[0] or "application/octet-stream"
            if ct != "application/pdf" and ct not in ("image/jpeg", "image/png", "image/webp", "image/bmp"):
                return self.out(415, {"error": "без перегляду"})
            return self.out(200, open(p, "rb").read(), ct)
        self.out(404, {"error": "немає"})

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        if not self.guard(self.headers.get("X-Token")):
            self.close_connection = True
            return self.out(403, {"error": "Оновіть сторінку"})
        if n > MAX:
            self.close_connection = True
            return self.out(413, {"error": "Файл більший за 100 МБ"})
        body = self.rfile.read(n)
        try:
            if self.path == "/api/upload":
                name = engine.nfc(urllib.parse.unquote(self.headers.get("X-Name") or "файл"))
                name = re.sub(r"[\\/:*?\"<>|\x00-\x1f]", "-", name).strip(" .") or "файл"
                stem, ext = os.path.splitext(name)
                with lock:                               # однакові назви не перезаписують одна одну
                    p = unique(INBOX, stem[:110] + ext[:10])
                    with open(p, "xb") as f:
                        f.write(body)
                return self.out(200, {"id": add(p, name)})
            q = json.loads(body or b"{}")
            if self.path == "/api/base":
                if q.get("path"):                        # папку вже вибрали у вікні програми складу
                    with lock:
                        set_base(q["path"])
                elif window:
                    import webview
                    r = window.create_file_dialog(webview.FileDialog.FOLDER, directory=os.path.dirname(BASE))
                    if r:
                        with lock:
                            set_base(r[0])
                return self.out(200, {"base": BASE})
            with lock:
                if self.path == "/api/save":
                    return self.out(200, {"saved": save(q)})
                if self.path == "/api/undo":
                    return self.out(200, {"id": undo()})
                if self.path == "/api/contractor":
                    return self.out(200, {"name": new_contractor(q.get("code"), q.get("name"))})
                if self.path == "/api/later":
                    it = items.get(q.get("id"))
                    if it and it["status"] == "ready":
                        shutil.move(it["path"], unique(LATER, it["orig"]))
                        del items[it["id"]]
                    return self.out(200, {})
                if self.path == "/api/open":
                    it = items.get(q.get("id"))
                    p = os.path.dirname(os.path.join(BASE, it["saved"])) if it and it.get("saved") else BASE
                    os.startfile(os.path.normpath(p))
                    return self.out(200, {})
            self.out(404, {"error": "немає"})
        except Duplicate as e:
            self.out(409, {"error": "Такий самий файл уже є в базі", "dup": str(e)})
        except ValueError as e:
            self.out(400, {"error": str(e)})
        except PermissionError:
            self.out(400, {"error": "Файл зайнятий іншою програмою. Закрийте його й спробуйте ще раз"})
        except Exception as e:
            self.out(500, {"error": "Помилка: " + str(e)[:200]})


def follow(pid):
    """Працюємо, поки відкрита програма складу. Розпочате збереження доводимо до кінця."""
    import ctypes
    k = ctypes.windll.kernel32
    k.OpenProcess.restype = ctypes.c_void_p
    h = k.OpenProcess(0x00100000, False, pid)            # SYNCHRONIZE
    if h:
        k.WaitForSingleObject(ctypes.c_void_p(h), 0xFFFFFFFF)
    with lock:
        os._exit(0)


def main():
    global window
    show = "--no-window" not in sys.argv
    os.makedirs(LATER, exist_ok=True)
    ThreadingHTTPServer.allow_reuse_address = False          # інакше Windows пустить дві програми на один порт
    try:
        srv = ThreadingHTTPServer(("127.0.0.1", PORT), H)
    except OSError:
        if show:
            import ctypes
            ctypes.windll.user32.MessageBoxW(0, "Програма вже відкрита.", TITLE, 0x40)
        return
    for f in sorted(os.listdir(INBOX)):                      # те, що не встигли розкласти минулого разу
        if os.path.isfile(os.path.join(INBOX, f)):
            add(os.path.join(INBOX, f), engine.nfc(f))
    if ARGS.get("parent"):
        threading.Thread(target=follow, args=(int(ARGS["parent"]),), daemon=True).start()
    if not show:
        return srv.serve_forever()
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    try:
        import webview
    except ImportError:                                      # окремо від Myas сторінка відкривається у браузері
        import webbrowser
        webbrowser.open(f"http://127.0.0.1:{PORT}/")
        while True:
            time.sleep(3600)
    window = webview.create_window(TITLE, f"http://127.0.0.1:{PORT}/", width=1360, height=880, min_size=(980, 640))
    webview.start(gui="edgechromium")
    os._exit(0)


if __name__ == "__main__":
    main()
