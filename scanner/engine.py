"""Розпізнавання документів: текст -> тип, номер, дата, контрагент."""
import html, json, os, re, subprocess, sys, unicodedata, zipfile
from collections import Counter

import cv2
import numpy as np
import pymupdf

HERE = os.path.dirname(os.path.abspath(__file__))
RES = getattr(sys, "_MEIPASS", HERE)              # у зібраному exe ресурси лежать поруч із ним
TESS = next((p for p in (os.path.join(RES, "tesseract", "tesseract.exe"), r"C:\Program Files\Tesseract-OCR\tesseract.exe",
                         os.path.expandvars(r"%LOCALAPPDATA%\Programs\Tesseract-OCR\tesseract.exe"))
             if os.path.exists(p)), "tesseract")
# власна компанія: її код і назва є в кожному документі, але вона не контрагент (Myas → Налаштування)
OWN_CODES = set(re.findall(r"\d{8,12}", os.environ.get("MYAS_OWN_CODES", "")))
OWN_NAME = re.sub(r"[^\w]+", " ", os.environ.get("MYAS_OWN_NAME", "").lower()).strip()
IMAGES = {".jpg", ".jpeg", ".png", ".bmp", ".tif", ".tiff", ".webp"}
SUPPORTED = IMAGES | {".pdf", ".docx", ".xlsx", ".xls"}

# тип -> (папка, коротка назва для файлу)
TYPES = {
    "Рахунок": "02_Рахунки",
    "Видаткова": "03_Видаткові накладні",
    "Акт": "04_Акти",
    "ТТН": "05_ТТН",
    "Податкова": "06_Податкові накладні",
    "Договір": "01_Договори",
    "Специфікація": "01_Договори",
    "Додаток": "01_Договори",
    "Додаткова угода": "01_Договори",
    "Оплата": "07_Оплати",
    "Реквізити": "08_Реквізити",
    "Лист": "09_Листи",
    "Гарантія": "10_Гарантії",
    "Інше": "11_Інше",
}


def nfc(s):
    return unicodedata.normalize("NFC", s)


# ---------------------------------------------------------------- текст
def _tess(img, psm=6, lang="ukr+eng"):
    ok, buf = cv2.imencode(".png", img)
    env = dict(os.environ, OMP_THREAD_LIMIT="1")
    r = subprocess.run([TESS, "stdin", "stdout", "--tessdata-dir", os.path.join(RES, "tessdata"),
                        "-l", lang, "--psm", str(psm), "--dpi", "300"],
                       input=buf.tobytes(), capture_output=True, timeout=90, env=env,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    return r.stdout.decode("utf8", "ignore")


def _clean(img):
    """Синя печатка й підпис зникають у синьому каналі, чорний текст лишається."""
    if img.ndim == 3:
        b, g, r = cv2.split(img[:, :, :3])
        bluish = (b.astype(int) - r.astype(int)) > 35
        gray = cv2.cvtColor(img[:, :, :3], cv2.COLOR_BGR2GRAY)
        gray[bluish] = np.maximum(gray, b)[bluish]
    else:
        gray = img
    h, w = gray.shape
    k = 2400 / max(h, w)
    if k > 1.15 or k < 0.6:
        k = min(k, 3) if k > 1 else 3300 / max(h, w)
        gray = cv2.resize(gray, None, fx=k, fy=k, interpolation=cv2.INTER_CUBIC if k > 1 else cv2.INTER_AREA)
    bg = cv2.medianBlur(cv2.dilate(gray, np.ones((15, 15), np.uint8)), 31)   # тіні й сірий фон
    return cv2.normalize(255 - cv2.absdiff(gray, bg), None, 0, 255, cv2.NORM_MINMAX)


def _deskew(gray):
    small = cv2.resize(gray, None, fx=0.35, fy=0.35, interpolation=cv2.INTER_AREA)
    ink = (small < 150).astype(np.uint8)
    h, w = ink.shape
    best, angle = -1, 0.0
    for a in np.arange(-6, 6.01, 0.5):
        m = cv2.getRotationMatrix2D((w / 2, h / 2), float(a), 1)
        prof = cv2.warpAffine(ink, m, (w, h)).sum(axis=1).astype(float)
        s = ((prof[1:] - prof[:-1]) ** 2).sum()
        if s > best * 1.0001:
            best, angle = s, float(a)
    if abs(angle) < 0.4:
        return gray
    h, w = gray.shape
    m = cv2.getRotationMatrix2D((w / 2, h / 2), angle, 1)
    return cv2.warpAffine(gray, m, (w, h), flags=cv2.INTER_CUBIC, borderValue=255)


def quality(t):
    """Частка нормальних українських слів: відрізняє текст від зіпсованого шару."""
    words = re.findall(r"[^\W\d_]{4,}", t)
    if not words:
        return 0.0
    good = sum(bool(re.fullmatch(r"[А-ЯІЇЄҐа-яіїєґ’'ʼ]+", w)) for w in words)
    return good / len(words)


def ocr(img):
    g = _deskew(_clean(img))
    t = _tess(g)
    if quality(t) < 0.45 or len(t) < 80:            # можливо, лежить на боці
        for rot in (cv2.ROTATE_90_CLOCKWISE, cv2.ROTATE_90_COUNTERCLOCKWISE, cv2.ROTATE_180):
            t2 = _tess(_deskew(cv2.rotate(g, rot)))
            if quality(t2) * min(len(t2), 600) > quality(t) * min(len(t), 600) * 1.3:
                t = t2
                if quality(t) > 0.7:
                    break
    return t


def _pix(page, dpi=220):
    p = page.get_pixmap(dpi=dpi, colorspace=pymupdf.csRGB, alpha=False)
    a = np.frombuffer(p.samples, np.uint8).reshape(p.height, p.width, 3)
    return a[:, :, ::-1].copy()


def _xls(path):
    b = open(path, "rb").read()
    out = []
    for s in (b, b[1:]):
        out += re.findall(r"[\u0400-\u04ffA-Za-z0-9 .,\"'№:/()\-«»]{4,}", s.decode("utf-16le", "ignore"))
    out += re.findall(r"[А-Яа-яІіЇїЄєA-Za-z0-9 .,\"№:/()\-]{6,}", b.decode("cp1251", "ignore"))
    return "\n".join(x for x in out if re.search(r"[А-Яа-яІіЇї0-9]{3}", x))


def _xlsx(path):
    plain = lambda x: html.unescape(re.sub(r"<[^>]+>", "", x))
    with zipfile.ZipFile(path) as z:
        low = {n.lower(): n for n in z.namelist()}
        ss = low.get("xl/sharedstrings.xml")
        strings = [plain(x) for x in re.findall(r"<si>(.*?)</si>", z.read(ss).decode("utf8", "ignore"), re.S)] if ss else []
        out = []
        for n in sorted(k for k in low if re.match(r"xl/worksheets/sheet\d+\.xml$", k))[:3]:
            for row in re.findall(r"<row\b.*?</row>", z.read(low[n]).decode("utf8", "ignore"), re.S)[:400]:
                cells = []
                for attrs, body in re.findall(r"<c\b([^>]*?)(?<!/)>(.*?)</c>", row, re.S):
                    v = re.search(r"<v>(.*?)</v>", body, re.S)
                    if 't="s"' in attrs and v and int(v[1]) < len(strings):
                        cells.append(strings[int(v[1])])
                    elif "<is>" in body:
                        cells.append(plain(body))
                    elif v:
                        cells.append(html.unescape(v[1]))
                if cells:
                    out.append(" ".join(cells))
    return "\n".join(out)


def read_text(path, pages=2):
    """-> (текст, спосіб)"""
    ext = os.path.splitext(path)[1].lower()
    if ext == ".pdf":
        with pymupdf.open(path) as d:
            t = "\n".join(d[i].get_text(sort=True) for i in range(min(pages, len(d))))
            # окремий випадок: текст є лише від сервісу підпису, а сам документ картинкою
            pics = len(d) and max((abs(pymupdf.Rect(i["bbox"]).get_area()) for i in d[0].get_image_info()), default=0)
            covered = len(d) and pics > 0.45 * d[0].rect.get_area()
            q = quality(t)
            latin_ok = len(t) > 300 and re.search(r"\b(invoice|contract|agreement|packing list)\b", t, re.I)
            if len(t.strip()) > 120 and (q > 0.6 or latin_ok) and not (covered and len(t) < 900):
                return nfc(t), "текст"
            o = "\n".join(ocr(_pix(d[i])) for i in range(min(pages if len(d) > 1 else 1, len(d))))
            return nfc(o if len(o) > 60 else t), "скан"
    if ext in IMAGES:
        img = cv2.imdecode(np.fromfile(path, np.uint8), cv2.IMREAD_COLOR)
        return (nfc(ocr(img)), "скан") if img is not None else ("", "скан")
    if ext == ".docx":
        with zipfile.ZipFile(path) as z:
            t = z.read("word/document.xml").decode("utf8", "ignore")
        t = re.sub(r"</w:p>|<w:br/>", "\n", t)
        return nfc(re.sub(r"[ \t]+", " ", html.unescape(re.sub(r"<[^>]+>", "", t)))), "текст"
    if ext == ".xlsx":
        return nfc(_xlsx(path)), "текст"
    if ext == ".xls":
        return nfc(_xls(path)), "текст"
    return "", "невідомо"


# ---------------------------------------------------------------- розбір
MONTHS = {"січ": 1, "лют": 2, "берез": 3, "квіт": 4, "трав": 5, "черв": 6, "лип": 7, "серп": 8, "верес": 9,
          "жовт": 10, "листоп": 11, "груд": 12, "янв": 1, "фев": 2, "март": 3, "апр": 4, "мая": 5, "июн": 6,
          "июл": 7, "авг": 8, "сент": 9, "окт": 10, "нояб": 11, "дек": 12}
_M = "|".join(sorted(MONTHS, key=len, reverse=True))
DATE = (r"(?:[«\"“]?\s*\d{1,2}\s*[»\"”]?\s*(?:%s)[а-яіїє]*\.?\s*20\d\d|\d{1,2}\s?[./,]\s?\d{1,2}\s?[./,]\s?(?:20)?\d\d(?!\d)|20\d\d-\d\d-\d\d)" % _M)
# «№» після OCR часто стає «Ме», «Мо», «Ne», «М»»
NUM = r"(?:№|N[oоeеgs°º]\.?|[МMХ][оoеe»](?![а-яіїє])|N\.?(?![a-zа-я])|М(?=\d)|#)\s*[:.]?\s*"
VAL = r"([A-ZА-ЯІЇЄa-zа-яіїє]{0,5}[-–/]?\s?\d(?:(?!від)[\w/\-–.])*)"


def parse_date(s):
    s = s.lower()
    m = re.search(r"(20\d\d)-(\d\d)-(\d\d)", s)
    if m:
        y, mo, d = map(int, m.groups())
    else:
        m = re.search(r"(\d{1,2})\s*[»\"”]?\s*(%s)[а-яіїє]*\.?\s*(20\d\d)" % _M, s)
        if m:
            d, mo, y = int(m[1]), MONTHS[m[2]], int(m[3])
        else:
            m = re.search(r"(\d{1,2})\s?[./,]\s?(\d{1,2})\s?[./,]\s?((?:20)?\d\d)(?!\d)", s)
            if not m:
                return ""
            d, mo, y = int(m[1]), int(m[2]), int(m[3])
            y += 2000 if y < 100 else 0
    if (y, mo, d) in ((2015, 12, 31), (2024, 8, 9)):   # дати наказу Мінфіну в шапці податкової
        return ""
    if not (1 <= d <= 31 and 1 <= mo <= 12 and 2015 <= y <= 2045):
        return ""
    return f"{y:04d}-{mo:02d}-{d:02d}"


HEADS = [
    ("Додаткова угода", r"додаткова\s+угода|угода\s+про\s+(?:розірв|анулю)"),
    ("Специфікація", r"специфікація"),
    ("Податкова", r"податкова\s+накладна|розрахунок\s+коригування"),
    ("ТТН", r"товарно[-\s]+транспортна(?:\s+накладна)?|\bcmr\b|packing\s+list"),
    ("Видаткова", r"видаткова\s+накладна|накладна"),
    ("Акт", r"акт\s+(?:здач|прийм|прийом|викон|надан|наданн|про\s+надан|№|n)|акт(?=\s*\n)|а\s?к\s?т\s+№"),
    ("Оплата", r"платіжна\s+інструкція|платіжне\s+доручення\s*№|квитанція\s+(?:про|№)"),
    ("Видаткова", r"універсальний\s+документ"),
    ("Рахунок", r"рахунок[-\s]*(?:фактура|на\s+оплату|договір)?|счет\s+на\s+оплату|\binvoice\b"),
    ("Гарантія", r"гарантійний\s+талон|гарантийный\s+талон"),
    ("Договір", r"договір(?:[-\s]*заявка)?|договор|\bcontract\b|agreement"),
    ("Додаток", r"додаток\s*(?:№|n|\d)"),
    ("Реквізити", r"виписка(?=\s+з\s+єд)|витяг(?=\s+(?:з|№))|\bстатут(?=\s*\n)"),
    ("Лист", r"лист[-\s]*(?:пояснення|запит)|вих\.?\s*№"),
]


def _candidates(t):
    """Усі заголовки з оцінкою: номер і дата поруч та місце на сторінці."""
    out = []
    for typ, rx in HEADS:
        for m in re.finditer(rx, t, re.I):
            tail = t[m.end():m.end() + 170]
            line_start = t.rfind("\n", 0, m.start()) + 1
            before = t[line_start:m.start()].strip()
            s = 0
            mm = re.match(r"[^\n№]{0,60}?\s*" + NUM + VAL, tail)
            num = mm[1] if mm else ""
            dm = re.match(r"[\s\S]{0,110}?(" + DATE + ")", tail, re.I)
            date = parse_date(dm[1]) if dm else ""
            if num:
                s += 3
            if date:
                s += 2
            if len(before) < 4:
                s += 3
            elif len(before) > 25:
                s -= 2
            if m[0][:1].isupper():
                s += 1
            if m[0].isupper():
                s += 1
            s += max(0, 2 - m.start() / 700)
            low = t[max(0, m.start() - 45):m.start()].lower()
            if re.search(r"до\s+(?:цього\s+)?$|згідно|на підставі|оплат[аи]\s+(?:цього|даного)|цього\s*$|даного\s*$|зразок|умов", low):
                s -= 5
            if typ == "Рахунок" and re.match(r"\s*(?:отримувача|iban|№?\s*ua\d|в\s+системі|/)", tail, re.I):
                s -= 6
            if typ in ("Договір", "Додаток") and not num and not date:
                s -= 2
            if typ == "Договір" and re.match(r"\s*:", tail):
                s -= 5
            out.append((s, -m.start(), typ, num, date))
    out.sort(reverse=True)
    return out


def norm_num(n):
    n = re.sub(r"\s+", "", n).strip(".,-–/")
    return re.sub(r"[\\/:*?\"<>|]", "-", n)[:30]


FN_TYPES = [("Податкова", r"податкова"), ("Додаткова угода", r"додаткова\s*угода"), ("Специфікація", r"специф"),
            ("ТТН", r"ттн|товарно-трансп|cmr"), ("Видаткова", r"видатков|накл|(?:^|\W)вн\W|vydatkova"),
            ("Акт", r"(?:^|[^а-яіїє])акт|\bakt"), ("Договір", r"догов[іо]р|contract|dohovor"),
            ("Рахунок", r"рах|rakhunok|invoice"), ("Оплата", r"payment|платіж")]


def _special(t):
    """Бланки, де номер і дата стоять у нестандартних місцях."""
    m = re.search(r"Податкова\s+накладна((?:\s+\d){8})\s+(\d+)", t)
    if m:
        d = re.sub(r"\s", "", m[1])
        return "Податкова", m[2], parse_date(f"{d[:2]}.{d[2:4]}.{d[4:]}")
    if re.search(r"платіжна\s+інструкція", t[:600], re.I):
        n = re.search(r"інструкції\s*\(№\)\s*:?\s*(\w+)", t, re.I) or re.search(r"\bN\s*(\d+)\s+\d\d\.\d\d\.\d{4}", t)
        d = re.search(r"(?:Дата\s+складання|до\s+виконання\s+від)\s*:?\s*(" + DATE + ")", t, re.I)
        return "Оплата", n[1] if n else "", parse_date(d[1]) if d else ""
    if re.search(r"товарно\W+транспортна", t[:900], re.I):
        m = re.search(r"транспортна\s+накладна\s*(?:\S{1,3}\s*[|:]?\s*)?([\w/\-]*\d[\w/\-]*)\s+(?:від\s+)?(" + DATE + ")", t, re.I)
        if m:
            return "ТТН", m[1], parse_date(m[2])
    return None


def parse(text, filename=""):
    """-> dict(type, number, date, sure[])"""
    sp = _special(text)
    if sp and sp[1] and sp[2]:
        return dict(type=sp[0], number=norm_num(sp[1]), date=sp[2], sure=["type", "number", "date"])
    c = _candidates(text)
    typ = num = date = ""
    score = 0
    if c and c[0][0] >= 2:
        score, _, typ, num, date = c[0]
        for s, _, ty, n, d in c[1:]:
            if ty == typ and s >= 1:
                num, date = num or n, date or d
    fn = nfc(os.path.splitext(filename)[0]).replace("_", " ")
    ftyp = next((ty for ty, rx in FN_TYPES if re.search(rx, fn, re.I)), "")
    sure = []
    if typ and score >= 5:
        sure.append("type")
    if not typ or (score < 5 and ftyp):
        typ = ftyp or typ or "Інше"
    if num:
        sure.append("number")
    else:
        m = re.search(NUM + VAL, fn) or re.search(r"(?:рахунок|рах|накладна|накл|вн|договір|акт)\.?\s*" + VAL, fn, re.I)
        if m and not re.fullmatch(r"\d\d[.,]\d\d[.,]\d{2,4}\W*", m[1]):
            num = m[1]
    if date:
        sure.append("date")
    else:
        date = parse_date(fn)
        if not date and text:
            m = re.search(DATE, text[:2500], re.I)
            date = parse_date(m[0]) if m else ""
    return dict(type=typ, number=norm_num(num), date=date, sure=sure)


# ---------------------------------------------------------------- контрагенти
FORMS = r"\b(?:тов|фоп|фо-п|пп|ат|прат|товариство з обмеженою відповідальністю|приватне підприємство|фізична особа[-\s]*підприємець|сгп|llc|b\.?v\.?)\b"


def codes(t):
    """Коди ЄДРПОУ/ІПН поруч зі словом-ознакою, з порядком появи."""
    out = []
    if re.search(r"Податкова\s+накладна|коригування", t):      # у бланку цифри коду стоять через пробіл
        for m in re.finditer(r"(?<![\d ])[ ]*((?:\d ){7,11}\d)(?![ ]*\d)", re.sub(r"[ \t]+", " ", t)):
            c = m[1].replace(" ", "")
            if len(c) in (8, 10, 12) and c not in OWN_CODES and c not in out:
                out.append(c)
    for m in re.finditer(r"(?:ЄДРПОУ|[ЄE€]ДР[ПN][ОO][УY]|ЗКПО|ІПН|IПН|РНОКПП|[Кк]од(?:\s+за)?|КОД|ДРФО|номер)[^\d\n]{0,25}(\d{8,12})(?!\d)", t):
        if m[1] not in OWN_CODES and m[1] not in out:
            out.append(m[1])
    for m in re.finditer(r"(?<![\d\w])(\d{8}|\d{10}|\d{12})(?![\d\w])", t):
        if m[1] not in OWN_CODES and m[1] not in out:
            out.append(m[1])
    return out


def ibans(t):
    s = re.sub(r"[ \u00a0]", "", t)
    return [x for x in dict.fromkeys(re.findall(r"UA\d{27}", s))]


def key(name):
    name = re.sub(r"^Без ЄДРПОУ\s+", "", name)
    n = re.sub(r"\([^)]*\)", " ", nfc(name).lower())
    n = re.sub(FORMS, " ", n)
    n = re.sub(r"\b\d{7,12}\b", " ", n)
    return re.sub(r"[^а-яіїєґa-z0-9]+", " ", n).strip()


def short_name(folder):
    n = re.sub(r"^(?:\d{7,12}|Без ЄДРПОУ)\s+", "", folder)
    n = re.sub(r"^(?:ТОВ|ПП|ТДВ|ФГ|ПОГ|ПрАТ|АТ)\s+(?=«)", "", n)     # «ФОП Прізвище» лишається
    n = re.sub(r"[«»]", "", re.sub(r"\([^)]*\)", "", n))
    return re.sub(r"\s+", " ", n).strip(" -")


def _squash(t):
    return re.sub(r"[^а-яіїєґa-z0-9]+", " ", t.lower())


def match(text, filename, book):
    """book: {папка: {"codes": {...}, "ibans": {...}, "names": [...]}} -> [(оцінка, папка, чому)]"""
    cs, ib = codes(text), set(ibans(text))
    sq = " " + _squash(text) + " "
    fn = " " + _squash(nfc(filename).replace("_", " ")) + " "
    res = []
    for folder, b in book.items():
        s, why = 0, []
        hit = [c for c in cs if c in b["codes"]]
        if hit:
            s += 10 - min(cs.index(hit[0]), 5) * 0.4
            why.append("код " + hit[0])
        if ib & set(b["ibans"]):
            s += 6
            why.append("рахунок IBAN")
        for n in b["names"]:
            if len(n) >= 3 and f" {n} " in sq:
                s += 5 + min(len(n), 20) / 10
                why.append("назва")
                break
            big = [w for w in n.split() if len(w) >= 4]
            if len(big) >= 2 and all(f" {w} " in sq for w in big[:3]):
                s += 4
                why.append("назва частково")
                break
        if any(len(n) >= 3 and f" {n} " in fn for n in b["names"]):
            s += 3
            why.append("назва файлу")
        if s:
            res.append((round(s, 1), folder, ", ".join(why)))
    res.sort(reverse=True)
    return res


def guess_new(text):
    """Назва нового контрагента з рядка «Постачальник»."""
    for m in re.finditer(r"(?:Постачальник|Продавець|Виконавець|Отримувач|Одержувач|Покупець|Замовник)\W{0,6}([^\n]{4,110})", text):
        s = re.split(r"\s{3,}|,|\bІПН\b|\bЄДРПОУ\b|\bкод\b|п/р|р/р", m[1])[0]
        s = re.sub(r"товариство\s+з\s+обмеженою\s+відповідальністю", "ТОВ", s, flags=re.I)
        s = re.sub(r"фізична\s+особа\s*[-–]?\s*підприємець|фо-п", "ФОП", s, flags=re.I)
        s = re.sub(r"[«»\"“”<>:|*?\\/]", " ", s)
        s = re.sub(r"\s+", " ", s).strip(" .-")
        if len(s) > 4 and not (len(OWN_NAME) > 2 and OWN_NAME in re.sub(r"[^\w]+", " ", s.lower())) and re.search(r"ТОВ|ФОП|ПП|[А-ЯІЇЄ]{3}", s):
            return s[:70]
    return ""


def file_name(date, typ, number, contractor, ext):
    parts = [date or "без-дати", typ, number or "без-номера", short_name(contractor) or "невідомо"]
    n = "_".join(re.sub(r"[\\/:*?\"<>|_\x00-\x1f]", "-", p).strip(" .") for p in parts)
    return n[:150] + ext.lower()
