# Модуль «Сканування документів»

Окрема програма, яку Myas запускає з папки `scanner` і показує в розділі «Сканування» (Windows).
Читає PDF, фото, Word і Excel, пропонує тип, номер, дату й контрагента, називає файл і кладе його в папку бази документів.
Працює лише на цьому комп'ютері (`127.0.0.1`), документи нікуди не надсилаються.

- **База документів** — звичайна папка з `01_Контрагенти/<ЄДРПОУ Назва>/…`. Якщо вибрати порожню папку, її буде створено.
- **Власна компанія** не вважається контрагентом: її назву й ЄДРПОУ вкажіть у Myas → Налаштування.
- Дані модуля (вхідні файли, довідник контрагентів, налаштування) лежать у `scanner/Дані`.

## Збірка

Python 3.11 (Windows), встановлений [Tesseract 5](https://github.com/UB-Mannheim/tesseract/wiki):

```
pip install -r requirements.txt
python build.py ..\dist\scanner
python smoke.py ..\dist\scanner
```

## Ліцензії

Модуль поширюється за **GNU AGPL-3.0** (файл `LICENSE`), бо використовує [PyMuPDF / MuPDF](https://github.com/pymupdf/PyMuPDF) © Artifex Software.
Решта Myas — окрема програма за ліцензією MIT; вони спілкуються лише через локальну адресу.
Початковий код модуля: https://github.com/myasnoemyasko/myas/tree/main/scanner

У збірку також входять: Tesseract OCR і моделі `tessdata_fast` (Apache-2.0), Leptonica (BSD-2-Clause), OpenCV (Apache-2.0),
NumPy (BSD-3-Clause), Python (PSF), бібліотеки з поставки Tesseract для Windows (зокрема Cairo, Pango, GLib — LGPL).
