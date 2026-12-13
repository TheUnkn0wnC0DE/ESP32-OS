"""Erzeugt die Test-PDFs für Y4 (eigener Inhalt, frei):

- desktop/tests/pdf/schrift.pdf: Text in eingebetteter TrueType-Schrift
  (DejaVu Sans aus matplotlib, Teilmenge; Lizenz Bitstream Vera/DejaVu,
  frei weitergebbar), darunter ein CCITT-Gruppe-4-Faxbild (Text, mit
  Pillow/libtiff kodiert).

    python esp32/werkzeuge/test_pdf_y4.py
"""
import io
import os
import zlib

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from PIL import Image, ImageDraw, ImageFont  # noqa: E402

HIER = os.path.dirname(os.path.abspath(__file__))
ZIEL = os.path.join(HIER, "..", "desktop", "tests", "pdf", "schrift.pdf")


def schrift_pdf() -> bytes:
    """Seite mit Text in DejaVu Sans, Schrift als TrueType eingebettet"""
    plt.rcParams["pdf.fonttype"] = 42
    plt.rcParams["font.family"] = "DejaVu Sans"
    plt.rcParams["pdf.compression"] = 6
    fig = plt.figure(figsize=(8.27, 11.69))
    fig.text(0.08, 0.92, "ESP32-OS: eingebettete Schrift", fontsize=24, color="#1a3c8c")
    zeilen = [
        "Dieser Text ist in DejaVu Sans gesetzt (TrueType, eingebettet).",
        "Umlaute: Grüsse aus Köln, Bäcker, Übermut – äöü ÄÖÜ ß.",
        "Ziffern 0123456789, Zeichen () [] {} @ # % & * + = ?",
        "Darunter: ein Faxbild (CCITT Gruppe 4).",
    ]
    for i, z in enumerate(zeilen):
        fig.text(0.08, 0.85 - i * 0.03, z, fontsize=13)
    fig.text(0.08, 0.70, "Kursiv und fett:", fontsize=13)
    fig.text(0.30, 0.70, "kursiv", fontsize=13, style="italic")
    fig.text(0.40, 0.70, "fett", fontsize=13, weight="bold")
    b = io.BytesIO()
    # ohne Erstellungsdatum (enthielte die Zeitzone)
    fig.savefig(b, format="pdf", metadata={"CreationDate": None})
    plt.close(fig)
    return b.getvalue()


def faxbild() -> tuple[int, int, bytes]:
    """Text als 1-Bit-Bild, CCITT Gruppe 4 (Streifendaten aus dem TIFF)"""
    w, h = 1200, 160
    im = Image.new("L", (w, h), 255)
    d = ImageDraw.Draw(im)
    try:
        f = ImageFont.truetype(os.path.join(os.path.dirname(matplotlib.__file__), "mpl-data", "fonts", "ttf", "DejaVuSans-Bold.ttf"), 64)
    except OSError:
        f = ImageFont.load_default()
    d.rectangle((4, 4, w - 5, h - 5), outline=0, width=6)
    d.text((40, 40), "FAX  CCITT G4", font=f, fill=0)
    # libtiff kodiert Bit 0 als Weiss (Pillow speichert MinIsBlack): umkehren
    bw = im.point(lambda v: 0 if v >= 128 else 255).convert("1")
    b = io.BytesIO()
    bw.save(b, "TIFF", compression="group4", tiffinfo={278: h})
    b.seek(0)
    t = Image.open(b)
    off, n = t.tag_v2[273], t.tag_v2[279]
    off = off[0] if isinstance(off, tuple) else off
    n = n[0] if isinstance(n, tuple) else n
    return w, h, b.getvalue()[off:off + n]


def fax_anhaengen(pdf: bytes, w: int, h: int, g4: bytes) -> bytes:
    """Inkrementelles Update: Faxbild als XObject, zusätzlicher Inhalt auf
    Seite 1 (Querverweis mit /Prev auf den alten)"""
    import re

    s = pdf.rindex(b"startxref") + 9
    alt = int(pdf[s:].split()[0])
    groesse = max(int(m) for m in re.findall(rb"/Size (\d+)", pdf))
    wurzel = re.findall(rb"/Root (\d+ \d+ R)", pdf)[-1].decode()
    # Objekte (Zeilenanfang „n 0 obj“ bis „endobj“), Seite 1 = erstes mit /Type /Page
    objekte = {int(m.group(1)): m.group(2) for m in re.finditer(rb"(?m)^(\d+) 0 obj\s*(.*?)endobj", pdf, re.S)}
    seite_nr = None
    for nr, koerper in objekte.items():
        if re.search(rb"/Type /Page\b(?!s)", koerper):
            seite_nr, seite = nr, koerper
            break
    assert seite_nr is not None, "Seite fehlt"
    alt_inhalt = re.search(rb"/Contents (\d+ \d+ R)", seite).group(1).decode()
    bild_nr, inhalt_nr, res_nr, xo_nr = groesse, groesse + 1, groesse + 2, groesse + 3
    neu = []
    neu.append((bild_nr, f"<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 1 "
                         f"/Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns {w} /Rows {h} >> /Length {len(g4)} >>\nstream\n".encode()
                + g4 + b"\nendstream"))
    zeichnen = zlib.compress(f"q 360 0 0 48 58 380 cm /Fax Do Q".encode())
    neu.append((inhalt_nr, f"<< /Length {len(zeichnen)} /Filter /FlateDecode >>\nstream\n".encode() + zeichnen + b"\nendstream"))
    # Ressourcen: alte übernehmen (Verweis oder direkt), Fax ergänzen
    alte_res = re.search(rb"/Resources (\d+ \d+ R)", seite)
    if alte_res:
        res = objekte[int(alte_res.group(1).split()[0])].strip()
    else:
        res = re.search(rb"/Resources (<<.*?>>)\s*/", seite, re.S).group(1)
    xo = re.search(rb"/XObject (\d+) 0 R", res)
    if xo:
        # XObject-Verzeichnis ist ein eigenes Objekt: Kopie mit /Fax
        alt_xo = objekte[int(xo.group(1))].strip()
        neu.append((xo_nr, alt_xo[:-2].rstrip() + b" /Fax %d 0 R >>" % bild_nr))
        res = res.replace(xo.group(0), b"/XObject %d 0 R" % xo_nr)
    elif b"/XObject <<" in res:
        res = res.replace(b"/XObject <<", b"/XObject << /Fax %d 0 R " % bild_nr, 1)
    else:
        res = res[:-2] + b"/XObject << /Fax %d 0 R >> >>" % bild_nr
    neu.append((res_nr, res))
    seite_neu = re.sub(rb"/Contents \d+ \d+ R", f"/Contents [{alt_inhalt} {inhalt_nr} 0 R]".encode(), seite)
    seite_neu = re.sub(rb"/Resources (\d+ \d+ R|<<.*?>>)(?=\s*/)", f"/Resources {res_nr} 0 R".encode(), seite_neu, count=1, flags=re.S)
    neu.append((seite_nr, seite_neu))
    out = bytearray(pdf)
    if not out.endswith(b"\n"):
        out += b"\n"
    orte = {}
    for nr, koerper in neu:
        orte[nr] = len(out)
        out += f"{nr} 0 obj\n".encode() + koerper + b"\nendobj\n"
    x = len(out)
    out += b"xref\n0 1\n0000000000 65535 f \n"
    for nr in sorted(orte):
        out += f"{nr} 1\n{orte[nr]:010} 00000 n \n".encode()
    out += f"trailer\n<< /Size {max(max(orte) + 1, groesse)} /Root {wurzel} /Prev {alt} >>\nstartxref\n{x}\n%%EOF\n".encode()
    return bytes(out)


def main() -> None:
    pdf = schrift_pdf()
    w, h, g4 = faxbild()
    pdf = fax_anhaengen(pdf, w, h, g4)
    with open(ZIEL, "wb") as f:
        f.write(pdf)
    print(f"{ZIEL}: {len(pdf)} Byte (Fax {len(g4)} Byte)")


if __name__ == "__main__":
    main()
