"""Lokale Update-Testquelle (Entwicklung, nie für ein Release).

Antwortet wie die GitHub-API unter `/releases/latest` und liefert die
Dateien eines Ordners aus. Die Firmware muss mit
`ESP32OS_UPDATE_QUELLE=http://<PC>:<PORT>` gebaut sein (nur dann nimmt sie
HTTP-Adressen an).

    python update_testquelle.py ORDNER [--port 8765] [--tag v9.9.9]
        [--sha-falsch] [--abbruch-nach BYTES] [--langsam KBS]

Jede Datei im ORDNER wird ein „Asset“. Fehlt `SHA256SUMS` bzw.
`guition-SHA256SUMS` oder eine `*.bin.sha256`, wird sie aus den Dateien
berechnet (Prüfsummen immer aus dem echten Inhalt).

Testfälle (Teil 2 des Auftrags vom 6.12.):
* `--sha-falsch`: Die Prüfsummen für `*esp32os.bin` sind falsch (letzte
  Ziffer verändert) – das Board muss das Update verwerfen.
* `--abbruch-nach N`: `*esp32os.bin` bricht nach N Bytes ab (Verbindung zu,
  Content-Length bleibt die volle Grösse) – Abbruch mitten im Download.
* `--langsam KBS`: Dateien höchstens mit KBS KB/s senden.

Jede Anfrage steht mit Uhrzeit auf stdout.
"""
import hashlib
import http.server
import json
import os
import socket
import sys
import time

args = sys.argv[1:]


def opt(name, standard=None):
    if name in args:
        i = args.index(name)
        wert = args[i + 1]
        del args[i:i + 2]
        return wert
    return standard


def schalter(name):
    if name in args:
        args.remove(name)
        return True
    return False


PORT = int(opt("--port", "8765"))
TAG = opt("--tag", "v9.9.9")
ABBRUCH = int(opt("--abbruch-nach", "0"))
LANGSAM = int(opt("--langsam", "0"))
SHA_FALSCH = schalter("--sha-falsch")
ORDNER = os.path.abspath(args[0])


def sha(pfad):
    h = hashlib.sha256()
    with open(pfad, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def verfaelschen(hexwert):
    return hexwert[:-1] + ("0" if hexwert[-1] != "0" else "1")


def erzeugte():
    """Prüfsummendateien, die im Ordner fehlen (Name → Inhalt)."""
    bins = sorted(n for n in os.listdir(ORDNER) if n.endswith(".bin"))
    summen = {n: sha(os.path.join(ORDNER, n)) for n in bins}
    if SHA_FALSCH:
        for n in summen:
            if n.endswith("esp32os.bin"):
                summen[n] = verfaelschen(summen[n])
    aus = {}
    for praefix in ("", "guition-"):
        teile = [f"{summen[n]}  {n}\n" for n in bins if n.startswith(praefix) and (praefix or not n.startswith("guition-"))]
        if teile:
            aus[f"{praefix}SHA256SUMS"] = "".join(teile).encode()
    for n in bins:
        aus[f"{n}.sha256"] = f"{summen[n]}  {n}\n".encode()
    return aus


def eigene_ip():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        s.connect(("10.255.255.255", 1))
        return s.getsockname()[0]
    finally:
        s.close()


IP = eigene_ip()


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *a):
        print(f"{time.strftime('%H:%M:%S')} {self.client_address[0]} {fmt % a}", flush=True)

    def senden(self, code, daten, typ="application/octet-stream", laenge=None, abbruch=0):
        self.send_response(code)
        self.send_header("Content-Type", typ)
        self.send_header("Content-Length", str(len(daten) if laenge is None else laenge))
        self.send_header("Connection", "close")
        self.end_headers()
        gesendet = 0
        schritt = 16 * 1024
        while gesendet < len(daten):
            stueck = daten[gesendet:gesendet + schritt]
            if abbruch and gesendet + len(stueck) >= abbruch:
                stueck = stueck[:abbruch - gesendet]
                self.wfile.write(stueck)
                self.wfile.flush()
                print(f"{time.strftime('%H:%M:%S')} ABBRUCH nach {abbruch} von {len(daten)} Bytes", flush=True)
                self.connection.shutdown(socket.SHUT_RDWR)
                self.close_connection = True
                return
            try:
                self.wfile.write(stueck)
            except (ConnectionError, OSError) as e:
                print(f"{time.strftime('%H:%M:%S')} Gegenseite getrennt nach {gesendet} Bytes: {e}", flush=True)
                return
            gesendet += len(stueck)
            if LANGSAM:
                time.sleep(len(stueck) / (LANGSAM * 1024))
        self.close_connection = True

    def do_GET(self):
        pfad = self.path.split("?")[0]
        extra = erzeugte()
        namen = sorted(set(os.listdir(ORDNER)) | set(extra))
        if pfad == "/releases/latest":
            j = {
                "tag_name": TAG,
                "name": f"ESP32-OS Testquelle {TAG}",
                "assets": [{"name": n, "browser_download_url": f"http://{IP}:{PORT}/{n}"} for n in namen],
            }
            self.senden(200, json.dumps(j).encode(), "application/json")
            return
        n = pfad.lstrip("/")
        if "/" in n or "\\" in n or n not in namen:
            self.senden(404, b"nicht gefunden", "text/plain")
            return
        if n in extra and not os.path.exists(os.path.join(ORDNER, n)):
            daten = extra[n]
        else:
            with open(os.path.join(ORDNER, n), "rb") as f:
                daten = f.read()
        abbruch = ABBRUCH if (ABBRUCH and n.endswith("esp32os.bin")) else 0
        self.senden(200, daten, abbruch=abbruch)


if __name__ == "__main__":
    print(f"Testquelle http://{IP}:{PORT} aus {ORDNER}, Tag {TAG}"
          f"{', Prüfsumme falsch' if SHA_FALSCH else ''}{f', Abbruch nach {ABBRUCH} Bytes' if ABBRUCH else ''}", flush=True)
    for n in sorted(os.listdir(ORDNER)):
        print(f"  {n} ({os.path.getsize(os.path.join(ORDNER, n))} Bytes)", flush=True)
    http.server.ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
