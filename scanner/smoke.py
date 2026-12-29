"""Перевірка зібраного модуля на вигаданому скані: python smoke.py <папка зі зібраним модулем>"""
import glob, json, os, re, socket, subprocess, sys, tempfile, time, urllib.parse, urllib.request
import pymupdf

exe = glob.glob(os.path.join(sys.argv[1], "*.exe"))[0]
W = tempfile.mkdtemp(prefix="myas_smoke_")
base, other = os.path.join(W, "база"), os.path.join(W, "чужа")
os.makedirs(base)
os.makedirs(other)
open(os.path.join(other, "файл.txt"), "w").close()

lines = ["Рахунок на оплату № 157 від 12 березня 2026 р.", "", "Постачальник: ТОВ «Приклад Плюс»", "код за ЄДРПОУ 12345678, м. Київ, вул. Прикладна, 1",
         "Покупець: ТОВ «Своя Компанія»", "код за ЄДРПОУ 87654321", "", "Кабель монтажний мідний, 100 м, ціна 45,00", "Всього до сплати з податком: 5400,00 грн"]
d = pymupdf.open()
p = d.new_page()
for i, s in enumerate(lines):
    p.insert_text((60, 90 + i * 28), s, fontsize=14, fontname="F0", fontfile=r"C:\Windows\Fonts\arial.ttf")
png = p.get_pixmap(dpi=200).tobytes("png")              # картинка, без текстового шару
scan = pymupdf.open()
q = scan.new_page()
q.insert_image(q.rect, stream=png)
pdf = scan.tobytes()

with socket.socket() as s:
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
url = f"http://127.0.0.1:{port}"
env = dict(os.environ, MYAS_SCAN_DATA=os.path.join(W, "дані"), MYAS_OWN_CODES="87654321", MYAS_OWN_NAME="Своя Компанія")
proc = subprocess.Popen([exe, "--no-window", f"--port={port}"], env=env)
try:
    for _ in range(120):
        try:
            page = urllib.request.urlopen(url, timeout=2).read().decode()
            break
        except OSError:
            time.sleep(0.5)
    token = re.search(r'const T="([^"]+)"', page)[1]

    def api(path, body=None, **h):
        r = urllib.request.Request(url + path, data=body if isinstance(body, bytes) or body is None else json.dumps(body).encode(), headers={"X-Token": token, **h})
        try:
            return json.load(urllib.request.urlopen(r, timeout=60))
        except urllib.error.HTTPError as e:
            return json.load(e)

    assert "error" in api("/api/base", {"path": other}) and os.listdir(other) == ["файл.txt"]
    api("/api/base", {"path": base})
    assert api("/api/state")["baseOk"], "база не створилася"
    iid = api("/api/upload", pdf, **{"X-Name": urllib.parse.quote("скан.pdf")})["id"]
    for _ in range(120):
        it = next(i for i in api("/api/state")["items"] if i["id"] == iid)
        if it["status"] != "reading":
            break
        time.sleep(0.5)
    got = {k: it.get(k) for k in ("type", "number", "date", "new_code", "new_name", "how", "error")}
    print(got)
    assert (it["type"], it["number"], it["date"], it["new_code"], it["how"]) == ("Рахунок", "157", "2026-03-12", "12345678", "скан"), got
    who = api("/api/contractor", {"code": "12345678", "name": "ТОВ «Приклад Плюс»"})["name"]
    saved = api("/api/save", {"id": iid, "type": it["type"], "number": it["number"], "date": it["date"], "contractor": who})["saved"]
    print(saved)
    assert os.path.isfile(os.path.join(base, saved)) and saved.endswith("2026-03-12_Рахунок_157_Приклад Плюс.pdf")
    print("Модуль працює")
finally:
    proc.kill()
