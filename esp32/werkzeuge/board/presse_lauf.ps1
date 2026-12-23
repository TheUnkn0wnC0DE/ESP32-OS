# Pressefotos am Board: je Szene ein Entwicklungs-Build, der das Programm
# beim Start (bzw. nach dem WLAN-Verbinden) öffnet, Fotos aus dem
# Framebuffer (bildschirmfoto.py) nach <Ziel>\<szene>\. Auswahl und Prüfung
# auf private Daten (WLAN-Name, IP, Namen) danach von Hand, die gewählten
# Bilder kommen nach docs/press/. Nur eigene Testdateien (Musik_Test,
# PDF_Test); das Wetter zeigt einen festen Ort, ohne ihn zu speichern.
# Oberfläche englisch (ESP32OS_SPRACHE, nur im Build). Am Ende normale
# Firmware (esp32os, bei Spielen auch doomapp/quakeapp).
#
#   powershell -File esp32\werkzeuge\board\presse_lauf.ps1 -Ziel C:\pfad\presse [-Szenen startmenue,browser]
param(
    [Parameter(Mandatory)][string]$Ziel,
    [string[]]$Szenen = @('startmenue', 'browser', 'dateimanager', 'pdf', 'wetter', 'taskmanager', 'musik', 'doom', 'quake'),
    [string]$Port = 'COM3',
    # Board am Port (Z45: ohne diese Angabe baute das Skript immer für das
    # Waveshare – am Guition-Port wäre die falsche Firmware gelandet)
    [ValidateSet('waveshare', 'guition')][string]$Board = 'waveshare'
)
# Logs als UTF-8 (PowerShell 5 schriebe mit *> UTF-16)
$env:PYTHONIOENCODING = 'utf-8'
$esp32 = Resolve-Path "$PSScriptRoot\..\.."
New-Item -ItemType Directory -Force $Ziel | Out-Null

function Umgebung-Leeren {
    Get-ChildItem Env: | Where-Object { $_.Name -like 'ESP32OS_*' -or $_.Name -like 'KONSOLE_*' } |
        ForEach-Object { Remove-Item "Env:$($_.Name)" }
}

function Bauen([string]$Nur, [string]$Log) {
    & powershell -NoProfile -File "$esp32\firmware\bauen_flashen.ps1" -Nur $Nur -Board $Board -Port $Port -Anhalten *> $Log
    if ($LASTEXITCODE -ne 0) { Umgebung-Leeren; Write-Host "BAU FEHLER $Nur (siehe $Log)"; exit 1 }
}

# Szene: Umgebung (Name=Wert), Fotozeiten, Laufzeit; Spiel = doomapp/quakeapp
$alle = [ordered]@{
    'desktop'      = @{ Umg = @{}; Bilder = '20'; Sek = 45 }
    # Z53: dunkles Design (nur im Testbuild an, nicht gespeichert)
    'dunkel'       = @{ Umg = @{ ESP32OS_DUNKEL_TEST = '1'; ESP32OS_START = 'einstellungen display' }; Bilder = '20'; Sek = 40 }
    # Z51: Schoner nach 15 s sperrt (Always-on), Tipp weckt, Tipp auf „Entsperren“
    'sperre'       = @{ Umg = @{ ESP32OS_SCHONER_S = '15'; ESP32OS_SPERRE_TEST = '1'; ESP32OS_AUTOPILOT = '32000:320:150:1,32120:320:150:0,38000:320:291:1,38120:320:291:0' }; Bilder = '28,35,44'; Sek = 60 }
    # Z67: Sperre nach 20 s ohne Berührung (Bildschirm bleibt an), Always-on
    # nach 45 s (nur dieser Build, nichts gespeichert)
    # Z79: Bilderrahmen nach 15 s, zwei Bilder im Wechsel (Ordner im internen
    # Speicher als Karte; nur ohne echte SD-Karte), danach aufwecken
    # Z115: Stil und Design per Tipp wechseln (Zeit bis zum neuen Bild)
    'stil_tipp'    = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,15000:!zeiten an,16000:!start einstellungen style,19000:!zeiten auf,20000:!knopf einstellungen 302,29000:!zeiten kolibri,30000:!knopf einstellungen 300,40000:!zeiten glas,41000:!knopf einstellungen 311,47000:!zeiten dunkel,48000:!knopf einstellungen 310,54000:!zeiten hell,55000:!knopf einstellungen 311,60000:!zeiten dunkel2,61000:!knopf einstellungen 310,66000:!zeiten hell2,67000:!ende einstellungen,68000:!messen' }; Bilder = '25'; Sek = 74 }
    # Z111/Z113/Z114: Vorschaubilder in „Dateien“ (auch im Stil KolibriOS), Menü zum Bild: Hintergrund, löschen
    'bilder'       = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,15000:!zeiten an,16000:!start dateimanager /rd/1/Zeichnungen,19500:!zeiten dateien_auf,35000:420:250:1,35020:420:245:1,35040:420:240:1,35060:420:235:1,35080:420:230:1,35100:420:225:1,35120:420:220:1,35140:420:215:1,35160:420:210:1,35180:420:205:1,35200:420:200:1,35220:420:195:1,35240:420:190:1,35260:420:185:1,35280:420:180:1,35300:420:175:1,35320:420:170:1,35340:420:165:1,35360:420:160:1,35380:420:155:1,35400:420:150:1,35420:420:150:0,36500:420:150:1,36520:420:155:1,36540:420:160:1,36560:420:165:1,36580:420:170:1,36600:420:175:1,36620:420:180:1,36640:420:185:1,36660:420:190:1,36680:420:195:1,36700:420:200:1,36720:420:205:1,36740:420:210:1,36760:420:215:1,36780:420:220:1,36800:420:225:1,36820:420:230:1,36840:420:235:1,36860:420:240:1,36880:420:245:1,36900:420:250:1,36920:420:250:0,38000:420:250:1,38020:420:247:1,38040:420:244:1,38060:420:241:1,38080:420:238:1,38100:420:235:1,38120:420:232:1,38140:420:229:1,38160:420:226:1,38180:420:223:1,38200:420:220:1,38220:420:217:1,38240:420:214:1,38260:420:211:1,38280:420:208:1,38300:420:205:1,38320:420:202:1,38340:420:199:1,38360:420:196:1,38380:420:193:1,38400:420:190:1,38420:420:190:0,39500:!zeiten dateien_rollen,41000:!stil 2 0,56000:!stil 0 0,57500:!ende dateimanager,59000:!start bildbetrachter /rd/1/logo.png,62000:!zeiten bild_auf,63000:!knopf bildbetrachter 7,77000:!knopf bildbetrachter 10,82000:!zeiten hintergrund,83000:!ende bildbetrachter,98000:!start einstellungen style,100500:!zeiten einst_auf,101000:!knopf einstellungen 302,106000:!zeiten stil_wechsel,106500:!knopf einstellungen 300,112000:!zeiten stil_zurueck,112500:!ende einstellungen,114000:!bild 0,116000:!start bildbetrachter,119500:!knopf bildbetrachter 100,122000:!knopf bildbetrachter 7,123500:!knopf bildbetrachter 11,138000:!knopf bildbetrachter 2,153000:!ende bildbetrachter,155000:!messen' }; Bilder = '24,45,66,87,127,141'; Sek = 162 }
    # Z116-Z118: Wetter mit Verlauf (heute, naechster Tag, gewischt), Frage nach dem Ort (ein Eintrag in der Taskleiste), Schnelleinstellungen hell und dunkel
    'verlauf'      = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'wetter zeigen:46.948:7.4474:Bern'; ESP32OS_AUTOPILOT = '12000:!stil 0 0,45000:!zeiten an,46000:!knopf wetter 30,52000:!zeiten verlauf,53000:!knopf wetter 41,59000:!zeiten naechster,61000:480:200:1,61020:466:200:1,61040:452:200:1,61060:438:200:1,61080:424:200:1,61100:410:200:1,61120:396:200:1,61140:382:200:1,61160:368:200:1,61180:354:200:1,61200:340:200:1,61220:326:200:1,61240:312:200:1,61260:298:200:1,61280:284:200:1,61300:270:200:1,61320:270:200:0,66000:!zeiten gewischt,67000:!knopf wetter 4,70000:!knopf wetter 2,76000:!ende wetter,77000:!start @schnell,82000:!stil 0 1,90000:!stil 0 0,98000:!messen' }; Bilder = '50,57,65,75,81,88'; Sek = 104 }
    # Z121: WLAN-Liste mit dem Finger rollen (Fotos zeigen fremde Netze: nie
    # ins Repo)
    'wlan_rollen'  = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,16000:!start einstellungen wifi,32000:400:260:1,32020:400:248:1,32040:400:236:1,32060:400:225:1,32080:400:213:1,32100:400:201:1,32120:400:190:1,32140:400:178:1,32160:400:166:1,32180:400:155:1,32200:400:143:1,32220:400:131:1,32240:400:120:1,32260:400:120:0,38000:400:260:1,38020:400:248:1,38040:400:236:1,38060:400:225:1,38080:400:213:1,38100:400:201:1,38120:400:190:1,38140:400:178:1,38160:400:166:1,38180:400:155:1,38200:400:143:1,38220:400:131:1,38240:400:120:1,38260:400:120:0,44000:400:140:1,44020:400:151:1,44040:400:163:1,44060:400:175:1,44080:400:186:1,44100:400:198:1,44120:400:210:1,44140:400:221:1,44160:400:233:1,44180:400:245:1,44200:400:256:1,44220:400:268:1,44240:400:280:1,44260:400:280:0,52000:!ende einstellungen,53000:!messen' }; Bilder = '30,36,42,49'; Sek = 60 }
    # Z116, Z117: Rückfrage im Bildbetrachter: ein Eintrag; Tipp daneben,
    # Verkleinern, zurück, Schliessen; danach die Schnelleinstellungen
    'frage'        = @{ Umg = @{ ESP32OS_KARTE_TEST = '1'; ESP32OS_AUTOPILOT = '12000:!stil 0 0,16000:!start bildbetrachter /sd0/1/ESP32-OS/Fotos/a.jpg,22000:!knopf bildbetrachter 7,24000:516:145:1,24080:516:145:0,30000:555:75:1,30080:555:75:0,35000:568:24:1,35080:568:24:0,40000:73:342:1,40080:73:342:0,45000:612:24:1,45080:612:24:0,50000:!ende bildbetrachter,51000:!start @schnell,56000:!stil 0 1,64000:!stil 0 0,66000:!messen' }; Bilder = '28,33,38,43,48,54,61'; Sek = 72 }
    # Z120, Z121: PDF ohne eigene Schrift; WLAN zweimal suchen, dann rollen
    # (Bilder mit fremden Netzen gehören nicht ins Repo)
    'pdf_wlan'     = @{ Umg = @{ ESP32OS_KARTE_TEST = '1'; ESP32OS_AUTOPILOT = '12000:!stil 0 0,16000:!start pdfbetrachter /sd0/1/bericht.pdf,26000:!ende pdfbetrachter,27000:!start pdfbetrachter /sd0/1/quickstart.pdf,35000:!ende pdfbetrachter,36000:!start einstellungen wifi,42000:564:70:1,42080:564:70:0,52000:564:70:1,52080:564:70:0,62000:400:260:1,62020:400:248:1,62040:400:237:1,62060:400:225:1,62080:400:213:1,62100:400:202:1,62120:400:190:1,62140:400:178:1,62160:400:167:1,62180:400:155:1,62200:400:143:1,62220:400:132:1,62240:400:120:1,62260:400:120:0' }; Bilder = '24,33,50,60,65'; Sek = 72 }
    'bilderrahmen' = @{ Umg = @{ ESP32OS_KARTE_TEST = '1'; ESP32OS_SCHONER_S = '15'; ESP32OS_SPERRE_TEST = 'fotos'; ESP32OS_AUTOPILOT = '100000:320:150:1,100120:320:150:0' }; Bilder = '30,88,105'; Sek = 120 }
    # Z78: sichern, zurückholen (zwei Tipps), Neustart – nur an einem Board
    # mit gesichertem Speicher
    'sicherung'    = @{ Umg = @{ ESP32OS_KARTE_TEST = '1'; ESP32OS_START = 'einstellungen storage'; ESP32OS_AUTOPILOT = '15000:!knopf einstellungen 165,24000:!knopf einstellungen 166,28000:!knopf einstellungen 166' }; Bilder = '12,20,26'; Sek = 50 }
    'sperre_zeit'  = @{ Umg = @{ ESP32OS_SCHONER_S = '45'; ESP32OS_SPERRE_TEST = '1'; ESP32OS_SPERREN_NACH_S = '20' }; Bilder = '15,32,55'; Sek = 65 }
    # Z81: Oberfläche in den drei Stilen (stellt Stil und Design am Board um)
    'oberflaeche'  = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,17000:!start @menu,21000:!ende @menu,21500:!start @schnell,25000:!ende @schnell,25500:!start einstellungen style,30000:!ende einstellungen,30500:!start dateimanager /sys,34500:!ende dateimanager,35000:!start rechner,38500:!ende rechner,39000:!stil 0 1,44000:!start @menu,48000:!ende @menu,48500:!start musik,52000:!ende musik,52500:!stil 2 0,58000:!start @menu,62000:!ende @menu,62500:!start einstellungen,66500:!ende einstellungen,67000:!start browser,76500:!ende browser,79000:!stil 0 0' }; Bilder = '16,20,24,29,33,37,43,47,51,57,61,65,75,84'; Sek = 95 }
    # Z81: Tempo der Oberfläche ohne Fotos dazwischen (Zeilen „Startmenü:“,
    # „Fenster eingeblendet“ im Log)
    'tempo'        = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,18000:!start @menu,21000:!ende @menu,22000:!start @menu,25000:!ende @menu,26000:!start einstellungen style,30000:!ende einstellungen,31000:!start dateimanager /sys,35000:!ende dateimanager,36000:!start rechner,39000:!ende rechner,40000:!start kalender,43000:!ende kalender,44000:!start @menu,47000:!ende @menu,48000:!messen,50000:!messen' }; Bilder = '54'; Sek = 60 }
    # Z81: Übergänge am Gerät (Zeilen „Übergang: N Stufen in M ms“): Seite,
    # Seite, Seite, zu, Monat, zu, dunkel, hell, zu, Startmenü, entsperren
    'bewegung'     = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,18000:!start einstellungen,22000:99:186:1,22080:99:186:0,24000:99:224:1,24080:99:224:0,26000:99:186:1,26080:99:186:0,32000:612:24:1,32080:612:24:0,34000:!start kalender,37000:535:70:1,37080:535:70:0,39000:542:26:1,39080:542:26:0,41000:!start einstellungen style,45000:413:238:1,45080:413:238:0,49000:275:238:1,49080:275:238:0,53000:612:24:1,53080:612:24:0,55000:!start @menu,58000:!ende @menu,60000:!start @sperre,64000:320:287:1,64080:320:287:0' }; Bilder = '68'; Sek = 75 }
    # Z85, Z86, Z88: Pille, Karte, Pause, Übersicht, gewählt, Übersicht, leer,
    # WLAN-Karte (zwei Messungen, danach zurückgenommen)
    'neu'          = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,17000:!start uhr,20000:!knopf uhr 4,21000:!knopf uhr 24,23000:74:336:1,23080:74:336:0,28000:320:336:1,28080:320:336:0,33000:!knopf @inselkarte 101,36000:100:60:1,36080:100:60:0,38000:!start kalender,41000:!start rechner,44000:!start einstellungen,48000:330:346:1,48025:330:333:1,48050:330:320:1,48075:330:307:1,48100:330:294:1,48125:330:281:1,48150:330:268:1,48175:330:255:1,48200:330:242:1,48230:330:242:0,53000:216:190:1,53080:216:190:0,56000:330:346:1,56025:330:333:1,56050:330:320:1,56075:330:307:1,56100:330:294:1,56125:330:281:1,56150:330:268:1,56175:330:255:1,56200:330:242:1,56230:330:242:0,60000:320:287:1,60080:320:287:0,64000:!start wlananalyse,69000:!knopf wlananalyse 13,72000:180:160:1,72080:180:160:0,77000:420:190:1,77080:420:190:0,85000:!knopf wlananalyse 40,87000:!knopf wlananalyse 40,89000:!ende wlananalyse,91000:!pruef 1,92000:!start @notify Probe vom Autopilot,98000:!start @schnell,103000:!ende @schnell' }; Bilder = '26,31,34,51,55,59,63,76,83,94,101'; Sek = 112 }
    'startmenue'   = @{ Umg = @{ ESP32OS_AUTOPILOT = '20000:40:340:1,20120:40:340:0' }; Bilder = '24'; Sek = 50 }
    'browser'      = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser https://en.wikipedia.org/wiki/ESP32' }; Bilder = '60,80'; Sek = 110 }
    'browser_hn'   = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser https://news.ycombinator.com/' }; Bilder = '45,70'; Sek = 100 }
    'browser_wiki' = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser https://en.m.wikipedia.org/wiki/ESP32' }; Bilder = '60,90,120'; Sek = 150 }
    # Z74: JavaScript samt Vorspann (js/vorspann.js, komprimiert im Abbild):
    # erwartet „JS/7/14/21/x/1“ (Event und querySelector kommen aus dem
    # Vorspann, normalize() aus den Unicode-Tabellen von QuickJS)
    'browser_js'   = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser data:text/html,<h1>fehlt</h1><script>document.querySelector("h1").textContent="JS/"+[1,2,3].map(x=>x*7).join("/")+"/"+new/**/Event("x").type+"/"+"u\u0308".normalize().length</script>' }; Bilder = '35'; Sek = 50 }
    'dateimanager' = @{ Umg = @{ ESP32OS_START = 'dateimanager /sys' }; Bilder = '20'; Sek = 45 }
    # ohne SD-Karte: ein Ordner im internen Speicher spielt sie
    'pdf_intern'   = @{ Umg = @{ ESP32OS_KARTE_TEST = '1'; ESP32OS_PDF_TEST = '1'; ESP32OS_START = 'pdfbetrachter /sd0/1/ESP32-OS/PDF_Test/quickstart.pdf' }; Bilder = '30'; Sek = 50 }
    'pdf'          = @{ Umg = @{ ESP32OS_PDF_TEST = '1'; ESP32OS_START = 'pdfbetrachter /sd0/1/ESP32-OS/PDF_Test/quickstart.pdf' }; Bilder = '25'; Sek = 50 }
    'wetter'       = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'wetter zeigen:46.948:7.4474:Bern' }; Bilder = '45,60'; Sek = 90 }
    'taskmanager'  = @{ Umg = @{ ESP32OS_START = 'info;matrix;passwordgen;taskmanager' }; Bilder = '25'; Sek = 50 }
    'musik'        = @{ Umg = @{ ESP32OS_MUSIK_TEST = '1'; ESP32OS_START = 'musik /sd0/1/ESP32-OS/Musik_Test/Test tone.mp3' }; Bilder = '5'; Sek = 40 }
    'appstore'     = @{ Umg = @{ ESP32OS_START = 'appstore' }; Bilder = '15'; Sek = 40 }
    # Z45: WLAN-Analyse mit echten Netzen (Fotos zeigen fremde WLAN-Namen:
    # nur lokal ansehen, nicht ins Repo)
    # Z59: Nachrichten mit echten Feeds (Vorgaben); Reiter SRF, heise, dann
    # erste Meldung von heise öffnen – speichert nichts
    'rss'          = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'rss'; ESP32OS_AUTOPILOT = '55000:!knopf rss 11,80000:!knopf rss 12,100000:!knopf rss 30' }; Bilder = '50,75,95,110'; Sek = 125 }
    # Z61: Dateien über WLAN (fester Schlüssel nur im Testbuild); das Skript
    # werkzeuge/board/dateiserver_pruefen.py liest währenddessen vom PC aus
    # Z72: erster Sender (SRF 3), leise; speichert nichts. Licht aus nach
    # 30 s: Der erste Tipp (52 s) weckt nur, der zweite wählt den Sender; ab
    # etwa 85 s spielt er bei dunklem Bildschirm mit WLAN im Sparbetrieb
    # weiter (Zeilen „Radio: … Vorrat“ im Log)
    'radio'        = @{ Umg = @{ ESP32OS_LAUTSTAERKE = '2'; ESP32OS_SCHONER_S = '30'; ESP32OS_START_NACH_WLAN = 'radio'; ESP32OS_AUTOPILOT = '52000:500:20:1,52120:500:20:0,55000:!knopf radio 100' }; Bilder = '54,75,120'; Sek = 150 }
    # Z87: Radio auf dem Sperrbildschirm: läuft, Pause, weiter, nächster
    # Sender, entsperren (danach die Glas-Insel); leise, speichert nichts
    'sperrradio'   = @{ Umg = @{ ESP32OS_LAUTSTAERKE = '2'; ESP32OS_START_NACH_WLAN = 'radio'; ESP32OS_AUTOPILOT = '12000:!stil 0 0,55000:!knopf radio 100,68000:!start @sperre,78000:427:220:1,78080:427:220:0,88000:427:220:1,88080:427:220:0,100000:473:220:1,100080:473:220:0,114000:320:287:1,114080:320:287:0,118000:!start @menu,121000:!ende @menu,122000:!ende radio' }; Bilder = '62,74,84,96,110,117'; Sek = 130 }
    # Z96: Klangbild im Radio, in der Glas-Insel und ihrer Karte; leise. Z98:
    # Zeit fürs geglättete Verdoppeln („halb x2“ im Log)
    'klang'        = @{ Umg = @{ ESP32OS_LAUTSTAERKE = '2'; ESP32OS_START_NACH_WLAN = 'radio'; ESP32OS_AUTOPILOT = '12000:!stil 0 0,20000:!messen,45000:!zeiten an,50000:!knopf radio 100,72000:!zeiten klang,73000:555:28:1,73080:555:28:0,84000:!zeiten insel,84500:320:336:1,84580:320:336:0,94000:!zeiten karte,95000:320:60:1,95080:320:60:0,97000:!ende radio' }; Bilder = '66,69,81,90'; Sek = 102 }
    # Z91, Z92: Uhren des Sperrbilds wählen, sperren, neben der Uhr
    # entsperren; Monatsblatt einschalten (bleibt an) und antippen
    'uhren'        = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,17000:!start einstellungen power,19500:400:285:1,19520:400:261:1,19540:400:237:1,19560:400:213:1,19580:400:189:1,19600:400:165:1,19620:400:141:1,19640:400:117:1,19660:400:93:1,19680:400:69:1,19710:400:69:0,21000:400:285:1,21020:400:261:1,21040:400:237:1,21060:400:213:1,21080:400:189:1,21100:400:165:1,21120:400:141:1,21140:400:117:1,21160:400:93:1,21180:400:69:1,21210:400:69:0,22500:400:285:1,22520:400:261:1,22540:400:237:1,22560:400:213:1,22580:400:189:1,22600:400:165:1,22620:400:141:1,22640:400:117:1,22660:400:93:1,22680:400:69:1,22710:400:69:0,25000:!knopf einstellungen 382,27000:!start @sperre,33000:440:287:1,33080:440:287:0,35000:!knopf einstellungen 383,37000:!start @sperre,43000:440:287:1,43080:440:287:0,45000:!knopf einstellungen 384,47000:!start @sperre,53000:440:287:1,53080:440:287:0,55000:!knopf einstellungen 385,57000:!start @sperre,63000:440:287:1,63080:440:287:0,65000:!knopf einstellungen 380,66500:!ende einstellungen,67500:!start einstellungen style,70000:400:285:1,70020:400:261:1,70040:400:237:1,70060:400:213:1,70080:400:189:1,70100:400:165:1,70120:400:141:1,70140:400:117:1,70160:400:93:1,70180:400:69:1,70210:400:69:0,71300:400:285:1,71320:400:261:1,71340:400:237:1,71360:400:213:1,71380:400:189:1,71400:400:165:1,71420:400:141:1,71440:400:117:1,71460:400:93:1,71480:400:69:1,71510:400:69:0,72600:400:285:1,72620:400:261:1,72640:400:237:1,72660:400:213:1,72680:400:189:1,72700:400:165:1,72720:400:141:1,72740:400:117:1,72760:400:93:1,72780:400:69:1,72810:400:69:0,73900:400:285:1,73920:400:261:1,73940:400:237:1,73960:400:213:1,73980:400:189:1,74000:400:165:1,74020:400:141:1,74040:400:117:1,74060:400:93:1,74080:400:69:1,74110:400:69:0,75200:400:285:1,75220:400:261:1,75240:400:237:1,75260:400:213:1,75280:400:189:1,75300:400:165:1,75320:400:141:1,75340:400:117:1,75360:400:93:1,75380:400:69:1,75410:400:69:0,76500:400:285:1,76520:400:261:1,76540:400:237:1,76560:400:213:1,76580:400:189:1,76600:400:165:1,76620:400:141:1,76640:400:117:1,76660:400:93:1,76680:400:69:1,76710:400:69:0,79500:!knopf einstellungen 175,81500:!ende einstellungen,87500:528:156:1,87580:528:156:0,93500:!ende kalender' }; Bilder = '24,31,41,51,61,80,86,91'; Sek = 115 }
    # Z94: Akzentfarbe richtet sich nach dem Hintergrund (danach wieder der
    # erste)
    'akzent'       = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,16000:!bild 1,20000:!start einstellungen style,30000:!bild 2,42000:!stil 0 1,52000:!bild 4,60000:!stil 0 0,64000:!ende einstellungen,66000:!bild 0' }; Bilder = '26,38,49,58,72'; Sek = 80 }
    # Z97, Z100, Z101, Z103: Notiz über die Bildschirmtastatur, Zeichnung,
    # beide als Widget einschalten (bleiben an) und antippen, vom Rand zurück;
    # Z104: langer Druck auf eine freie Stelle, Widgets wählen
    'kacheln'      = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,14000:!start notizen,16000:!knopf notizen 2,17000:!knopf notizen 4,19000:123:197:1,19080:123:197:0,19220:368:197:1,19300:368:197:0,19440:368:289:1,19520:368:289:0,19660:393:243:1,19740:393:243:0,19880:50:243:1,19960:50:243:0,20100:319:197:1,20180:319:197:0,20320:197:243:1,20400:197:243:0,20540:620:197:1,20620:620:197:0,20760:417:289:1,20840:417:289:0,20980:368:197:1,21060:368:197:0,21200:442:243:1,21280:442:243:0,21420:221:289:1,21500:221:289:0,21640:295:243:1,21720:295:243:0,21860:620:197:1,21940:620:197:0,22080:319:289:1,22160:319:289:0,22300:172:197:1,22380:172:197:0,22520:417:197:1,22600:417:197:0,22740:221:197:1,22820:221:197:0,22960:620:197:1,23040:620:197:0,23180:393:243:1,23260:393:243:0,23400:50:243:1,23480:50:243:0,23620:197:243:1,23700:197:243:0,23840:197:243:1,23920:197:243:0,24060:123:197:1,24140:123:197:0,24280:123:197:1,24360:123:197:0,25500:!knopf notizen 3,27000:!ende notizen,28000:!start malen,29500:!knopf malen 104,30200:60:200:1,30220:85:196:1,30240:110:192:1,30260:135:188:1,30280:160:184:1,30300:185:180:1,30320:210:176:1,30340:235:172:1,30360:260:168:1,30380:285:164:1,30400:310:160:1,30420:335:156:1,30440:360:152:1,30460:385:148:1,30480:410:144:1,30500:435:140:1,30520:460:136:1,30540:485:132:1,30560:510:128:1,30580:535:124:1,30600:560:120:1,30620:560:120:0,31500:!knopf malen 101,32200:100:250:1,32220:120:250:1,32240:140:250:1,32260:160:250:1,32280:180:250:1,32300:200:250:1,32320:220:250:1,32340:240:250:1,32360:260:250:1,32380:280:250:1,32400:300:250:1,32420:320:250:1,32440:340:250:1,32460:360:250:1,32480:380:250:1,32500:400:250:1,32520:420:250:1,32540:440:250:1,32560:460:250:1,32580:480:250:1,32600:500:250:1,32620:500:250:0,33400:!knopf malen 103,34100:60:290:1,34120:86:289:1,34140:112:289:1,34160:138:288:1,34180:164:288:1,34200:190:287:1,34220:216:287:1,34240:242:286:1,34260:268:286:1,34280:294:285:1,34300:320:285:1,34320:346:284:1,34340:372:284:1,34360:398:283:1,34380:424:283:1,34400:450:282:1,34420:476:282:1,34440:502:281:1,34460:528:281:1,34480:554:280:1,34500:580:280:1,34520:580:280:0,35500:!knopf malen 25,38000:!ls /rd/1/Zeichnungen,38200:!ende malen,40000:!start einstellungen style,42000:400:285:1,42020:400:263:1,42040:400:241:1,42060:400:220:1,42080:400:198:1,42100:400:177:1,42120:400:155:1,42140:400:133:1,42160:400:112:1,42180:400:90:1,42200:400:69:1,42220:400:69:0,43050:400:285:1,43070:400:263:1,43090:400:241:1,43110:400:220:1,43130:400:198:1,43150:400:177:1,43170:400:155:1,43190:400:133:1,43210:400:112:1,43230:400:90:1,43250:400:69:1,43270:400:69:0,44100:400:285:1,44120:400:263:1,44140:400:241:1,44160:400:220:1,44180:400:198:1,44200:400:177:1,44220:400:155:1,44240:400:133:1,44260:400:112:1,44280:400:90:1,44300:400:69:1,44320:400:69:0,45150:400:285:1,45170:400:263:1,45190:400:241:1,45210:400:220:1,45230:400:198:1,45250:400:177:1,45270:400:155:1,45290:400:133:1,45310:400:112:1,45330:400:90:1,45350:400:69:1,45370:400:69:0,46200:400:285:1,46220:400:263:1,46240:400:241:1,46260:400:220:1,46280:400:198:1,46300:400:177:1,46320:400:155:1,46340:400:133:1,46360:400:112:1,46380:400:90:1,46400:400:69:1,46420:400:69:0,47250:400:285:1,47270:400:263:1,47290:400:241:1,47310:400:220:1,47330:400:198:1,47350:400:177:1,47370:400:155:1,47390:400:133:1,47410:400:112:1,47430:400:90:1,47450:400:69:1,47470:400:69:0,48800:!knopf einstellungen 176,50200:!knopf einstellungen 177,53500:!ende einstellungen,60000:!knopf @icon 206,64000:!ende notizen,65000:!knopf @icon 207,70000:!ende bildbetrachter,71000:!start dateimanager /rd/1/Zeichnungen,75000:1:170:1,75025:18:170:1,75050:35:171:1,75075:53:171:1,75100:70:172:1,75125:87:173:1,75150:105:173:1,75175:122:174:1,75200:140:175:1,75225:140:175:0,79000:!ende dateimanager,80000:!start sudoku,84000:!ende sudoku,86000:636:150:1,86750:636:150:0,90000:!knopf @icon 11,95000:!ende einstellungen' }; Bilder = '24,35,51,58,63,69,74,78,83,88,93'; Sek = 125 }
    # Z109, Z110: Widget-Stapel (gross, klein, Foto öffnen), Galerie (öffnen,
    # rollen, Bild, zurück); legt drei kleine Zeichnungen an, misst Malen
    'stapel'       = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,13000:!widgets 255,14000:!ls /rd/1/Zeichnungen,15000:!zeiten an,21500:530:170:1,21520:530:165:1,21540:530:160:1,21560:530:155:1,21580:530:150:1,21600:530:145:1,21620:530:140:1,21640:530:135:1,21660:530:130:1,21680:530:125:1,21700:530:120:1,21720:530:120:0,26000:530:170:1,26020:530:165:1,26040:530:160:1,26060:530:155:1,26080:530:150:1,26100:530:145:1,26120:530:140:1,26140:530:135:1,26160:530:130:1,26180:530:125:1,26200:530:120:1,26220:530:120:0,28500:!zeiten stapel_gross,31000:530:270:1,31015:530:263:1,31030:530:256:1,31045:530:250:1,31060:530:243:1,31075:530:236:1,31090:530:230:1,31105:530:230:0,31300:530:270:1,31315:530:263:1,31330:530:256:1,31345:530:250:1,31360:530:243:1,31375:530:236:1,31390:530:230:1,31405:530:230:0,32300:!zeiten stapel_klein,35000:!knopf @icon 205,40000:!ende bildbetrachter,41000:!start malen,42500:!knopf malen 104,43000:60:200:1,43020:85:196:1,43040:110:192:1,43060:135:188:1,43080:160:184:1,43100:185:180:1,43120:210:176:1,43140:235:172:1,43160:260:168:1,43180:285:164:1,43200:310:160:1,43220:335:156:1,43240:360:152:1,43260:385:148:1,43280:410:144:1,43300:435:140:1,43320:460:136:1,43340:485:132:1,43360:510:128:1,43380:535:124:1,43400:560:120:1,43420:560:120:0,44400:!zeiten malen_auf,44600:!knopf malen 21,45050:!knopf malen 26,45500:!knopf malen 22,45950:!knopf malen 26,46400:!knopf malen 20,46850:!knopf malen 102,47600:!zeiten malen_tippen,48000:!knopf malen 25,49300:!knopf malen 25,50600:!knopf malen 25,53000:!ende malen,54000:!zeiten vor_galerie,55000:!start bildbetrachter,60000:!zeiten galerie_auf,61000:300:270:1,61020:300:264:1,61040:300:258:1,61060:300:252:1,61080:300:246:1,61100:300:240:1,61120:300:234:1,61140:300:228:1,61160:300:222:1,61180:300:216:1,61200:300:210:1,61220:300:204:1,61240:300:198:1,61260:300:192:1,61280:300:186:1,61300:300:180:1,61320:300:174:1,61340:300:168:1,61360:300:162:1,61380:300:156:1,61400:300:150:1,61420:300:150:0,62500:300:150:1,62520:300:156:1,62540:300:162:1,62560:300:168:1,62580:300:174:1,62600:300:180:1,62620:300:186:1,62640:300:192:1,62660:300:198:1,62680:300:204:1,62700:300:210:1,62720:300:216:1,62740:300:222:1,62760:300:228:1,62780:300:234:1,62800:300:240:1,62820:300:246:1,62840:300:252:1,62860:300:258:1,62880:300:264:1,62900:300:270:1,62920:300:270:0,63500:300:270:1,63520:300:263:1,63540:300:256:1,63560:300:249:1,63580:300:242:1,63600:300:235:1,63620:300:228:1,63640:300:221:1,63660:300:214:1,63680:300:207:1,63700:300:200:1,63720:300:193:1,63740:300:186:1,63760:300:179:1,63780:300:172:1,63800:300:165:1,63820:300:158:1,63840:300:151:1,63860:300:144:1,63880:300:137:1,63900:300:130:1,63920:300:130:0,64200:!zeiten galerie_rollen,66500:!knopf bildbetrachter 104,71500:!knopf bildbetrachter 6,75500:!zeiten galerie_bild,76500:!ende bildbetrachter,77500:!start schach,80500:!zeiten schach,81000:!ende schach,82000:!widgets 47,85000:!messen' }; Bilder = '20,24,29,33,38,59,65,70,74,79'; Sek = 110 }
    # Wie flüssig ist die Bedienung? Zeilen „ZEIT …“ im Log
    'bedienen'     = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,15500:!zeiten an,16000:!start einstellungen style,18700:!zeiten einst_auf,19000:420:285:1,19020:420:271:1,19040:420:258:1,19060:420:245:1,19080:420:231:1,19100:420:218:1,19120:420:205:1,19140:420:191:1,19160:420:178:1,19180:420:165:1,19200:420:151:1,19220:420:138:1,19240:420:125:1,19260:420:111:1,19280:420:98:1,19300:420:85:1,19320:420:85:0,20800:420:285:1,20820:420:271:1,20840:420:258:1,20860:420:245:1,20880:420:231:1,20900:420:218:1,20920:420:205:1,20940:420:191:1,20960:420:178:1,20980:420:165:1,21000:420:151:1,21020:420:138:1,21040:420:125:1,21060:420:111:1,21080:420:98:1,21100:420:85:1,21120:420:85:0,22600:420:285:1,22620:420:271:1,22640:420:258:1,22660:420:245:1,22680:420:231:1,22700:420:218:1,22720:420:205:1,22740:420:191:1,22760:420:178:1,22780:420:165:1,22800:420:151:1,22820:420:138:1,22840:420:125:1,22860:420:111:1,22880:420:98:1,22900:420:85:1,22920:420:85:0,24400:420:85:1,24420:420:98:1,24440:420:111:1,24460:420:125:1,24480:420:138:1,24500:420:151:1,24520:420:165:1,24540:420:178:1,24560:420:191:1,24580:420:205:1,24600:420:218:1,24620:420:231:1,24640:420:245:1,24660:420:258:1,24680:420:271:1,24700:420:285:1,24720:420:285:0,26200:420:85:1,26220:420:98:1,26240:420:111:1,26260:420:125:1,26280:420:138:1,26300:420:151:1,26320:420:165:1,26340:420:178:1,26360:420:191:1,26380:420:205:1,26400:420:218:1,26420:420:231:1,26440:420:245:1,26460:420:258:1,26480:420:271:1,26500:420:285:1,26520:420:285:0,28000:!zeiten einst_rollen,28500:!knopf einstellungen 201,29800:!knopf einstellungen 203,31100:!knopf einstellungen 204,32400:!knopf einstellungen 205,33700:!knopf einstellungen 202,35000:!knopf einstellungen 200,36300:!zeiten einst_seiten,36400:!ende einstellungen,37500:!zeiten einst_zu,37800:!start dateimanager /sys,40300:!zeiten datei_auf,40600:300:270:1,40620:300:259:1,40640:300:248:1,40660:300:238:1,40680:300:227:1,40700:300:216:1,40720:300:206:1,40740:300:195:1,40760:300:184:1,40780:300:174:1,40800:300:163:1,40820:300:152:1,40840:300:142:1,40860:300:131:1,40880:300:120:1,40900:300:110:1,40920:300:110:0,42400:300:270:1,42420:300:259:1,42440:300:248:1,42460:300:238:1,42480:300:227:1,42500:300:216:1,42520:300:206:1,42540:300:195:1,42560:300:184:1,42580:300:174:1,42600:300:163:1,42620:300:152:1,42640:300:142:1,42660:300:131:1,42680:300:120:1,42700:300:110:1,42720:300:110:0,44200:300:270:1,44220:300:259:1,44240:300:248:1,44260:300:238:1,44280:300:227:1,44300:300:216:1,44320:300:206:1,44340:300:195:1,44360:300:184:1,44380:300:174:1,44400:300:163:1,44420:300:152:1,44440:300:142:1,44460:300:131:1,44480:300:120:1,44500:300:110:1,44520:300:110:0,46000:!zeiten datei_rollen,46100:!ende dateimanager,47500:24:336:1,47580:24:336:0,49000:24:336:1,49080:24:336:0,50200:24:336:1,50280:24:336:0,51700:24:336:1,51780:24:336:0,52900:24:336:1,52980:24:336:0,54400:24:336:1,54480:24:336:0,55600:!zeiten menue,56100:24:336:1,56180:24:336:0,57600:!zeiten menue_auf,57700:!ende @menu,58600:!start rechner,60600:!zeiten rechner_auf,60900:330:230:1,60980:330:230:0,61350:378:230:1,61430:378:230:0,61800:426:230:1,61880:426:230:0,62250:330:230:1,62330:330:230:0,62700:378:230:1,62780:378:230:0,63150:426:230:1,63230:426:230:0,63600:330:230:1,63680:330:230:0,64050:378:230:1,64130:378:230:0,64500:!zeiten rechner_tasten,64700:330:14:1,64725:334:14:1,64750:338:14:1,64775:342:14:1,64800:346:14:1,64825:350:14:1,64850:354:14:1,64875:358:14:1,64900:362:14:1,64925:366:14:1,64950:370:14:1,64975:374:14:1,65000:378:14:1,65025:382:14:1,65050:386:14:1,65075:390:14:1,65100:386:14:1,65125:382:14:1,65150:378:14:1,65175:374:14:1,65200:370:14:1,65225:366:14:1,65250:362:14:1,65275:358:14:1,65300:354:14:1,65325:350:14:1,65350:346:14:1,65375:342:14:1,65400:338:14:1,65425:334:14:1,65450:330:14:1,65480:330:14:0,67200:!zeiten ziehen,67300:!ende rechner' }; Bilder = '18,70'; Sek = 73 }
    # Wie lange dauert es vom Start eines Programms bis zum fertigen Bild
    # („start“)? Zweimal, danach ohne Übergänge
    'oeffnen'      = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,14500:!zeiten an,15000:!start einstellungen,16500:!ende einstellungen,17100:!start dateimanager,18600:!ende dateimanager,19200:!start rechner,20700:!ende rechner,21300:!start notizen,22800:!ende notizen,23400:!start uhr,24900:!ende uhr,25500:!start kalender,27000:!ende kalender,27600:!start musik,29100:!ende musik,29700:!start wetter,31200:!ende wetter,31800:!start taskmanager,33300:!ende taskmanager,33900:!start umrechner,35400:!ende umrechner,36000:!start schach,37500:!ende schach,38100:!start info,39600:!ende info,40200:!zeiten kalt,40500:!start einstellungen,42000:!ende einstellungen,42600:!start dateimanager,44100:!ende dateimanager,44700:!start rechner,46200:!ende rechner,46800:!start notizen,48300:!ende notizen,48900:!start uhr,50400:!ende uhr,51000:!start kalender,52500:!ende kalender,53100:!start musik,54600:!ende musik,55200:!start wetter,56700:!ende wetter,57300:!start taskmanager,58800:!ende taskmanager,59400:!start umrechner,60900:!ende umrechner,61500:!start schach,63000:!ende schach,63600:!start info,65100:!ende info,65700:!zeiten warm,66000:!bewegung 0,66100:!start einstellungen,67600:!ende einstellungen,68200:!start dateimanager,69700:!ende dateimanager,70300:!start rechner,71800:!ende rechner,72400:!start notizen,73900:!ende notizen,74500:!start uhr,76000:!ende uhr,76600:!start kalender,78100:!ende kalender,78700:!start musik,80200:!ende musik,80800:!start wetter,82300:!ende wetter,82900:!start taskmanager,84400:!ende taskmanager,85000:!start umrechner,86500:!ende umrechner,87100:!start schach,88600:!ende schach,89200:!start info,90700:!ende info,91300:!zeiten ohne,91600:!bewegung 1' }; Bilder = '20,60'; Sek = 97 }
    # Z75: Fernbedienung mit festem Schlüssel; waehrenddessen am PC
    # fern_pruefen.py <IP> <Ordner> (misst Bilder und Reaktionszeit)
    'fern'         = @{ Umg = @{ ESP32OS_DATEISERVER_TEST = '1'; ESP32OS_START_NACH_WLAN = 'fern' }; Bilder = '30,75'; Sek = 90 }
    'dateiserver'  = @{ Umg = @{ ESP32OS_DATEISERVER_TEST = '1'; ESP32OS_START_NACH_WLAN = 'dateiserver' }; Bilder = '40,100'; Sek = 120 }
    # Z47: Meshtastic (Beta) – ohne Modul: Hinweis, Pins wieder frei
    'meshtastic'   = @{ Umg = @{ ESP32OS_START = 'meshtastic' }; Bilder = '25'; Sek = 45 }
    # Z63: Schach – Stufe Schwer, Schwarz spielen (Computer eröffnet),
    # e7-e5 (Computer antwortet); Rechenzeit im Log; speichert nichts
    'schach'       = @{ Umg = @{ ESP32OS_SCHACH_TEST = '1'; ESP32OS_START = 'schach'; ESP32OS_AUTOPILOT = '15000:537:205:1,15120:537:205:0,17000:368:247:1,17120:368:247:0,24000:138:240:1,24120:138:240:0,25500:138:182:1,25620:138:182:0' }; Bilder = '22,32'; Sek = 45 }
    'wlananalyse'  = @{ Umg = @{ ESP32OS_START = 'wlananalyse' }; Bilder = '30,55'; Sek = 70 }
    'ogg'          = @{ Umg = @{ ESP32OS_MUSIK_TEST = '1'; ESP32OS_OGG_TEST = $env:PRESSE_OGG; ESP32OS_START = 'musik /sd0/1/ESP32-OS/Musik_Test/Test.ogg' }; Bilder = '1,2'; Sek = 35 }
    'doom'         = @{ Umg = @{ KONSOLE_START = 'doom' }; Spiel = 'doomapp'; Bilder = '35,50,65'; Sek = 90 }
    'quake'        = @{ Umg = @{ KONSOLE_START = 'quake' }; Spiel = 'quakeapp'; Bilder = '40,60,80'; Sek = 110 }
}

$spiele = @()
# mit -File kommt die Liste als ein Text („a,b,c“)
$Szenen = @($Szenen | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
foreach ($s in $Szenen) {
    $sz = $alle[$s]
    if (-not $sz) { Write-Host "Unbekannte Szene $s"; exit 1 }
    $z = "$Ziel\$s"
    New-Item -ItemType Directory -Force $z | Out-Null
    Umgebung-Leeren
    if ($sz.Spiel) {
        # Spielprogramm mit Fotozeiten, ESP32-OS startet direkt ins Spiel
        $env:KONSOLE_BILDER = $sz.Bilder
        Bauen $sz.Spiel "$z\bau_spiel.log"
        Umgebung-Leeren
        $spiele += $sz.Spiel
    } else {
        $env:KONSOLE_BILDER = $sz.Bilder
    }
    foreach ($k in $sz.Umg.Keys) { Set-Item "Env:$k" $sz.Umg[$k] }
    # Oberfläche englisch (nur in diesem Build, die Einstellung bleibt)
    $env:ESP32OS_SPRACHE = 'en'
    Bauen 'esp32os' "$z\bau.log"
    Umgebung-Leeren
    cmd /c "python `"$esp32\firmware\bildschirmfoto.py`" $($sz.Sek) `"$z`" $Port --reset --name $s > `"$z\board_log.txt`" 2>&1"
    & python "$esp32\firmware\werkzeuge\log_schwaerzen.py" "$z\board_log.txt" | Out-Null
    $log = Get-Content "$z\board_log.txt" -Encoding UTF8
    $abst = @($log | Select-String -Pattern 'Guru Meditation|abort\(\) was called|PANIK:|ABSTURZ: Programm|Speicher voll|zu wenig Systemspeicher|kein Start').Count
    $bilder = @(Get-ChildItem "$z\$s*.png" -ErrorAction SilentlyContinue).Count
    Write-Host "$s - Bilder $bilder, Abstuerze $abst"
}

# normale Firmware zurück
Umgebung-Leeren
foreach ($sp in ($spiele | Select-Object -Unique)) {
    & powershell -NoProfile -File "$esp32\firmware\bauen_flashen.ps1" -Nur $sp -Board $Board -Port $Port *> "$Ziel\bau_normal_$sp.log"
    if ($LASTEXITCODE -ne 0) { Write-Host "NORMALES $sp NICHT GESCHRIEBEN (siehe $Ziel\bau_normal_$sp.log)"; exit 1 }
}
& powershell -NoProfile -File "$esp32\firmware\bauen_flashen.ps1" -Nur esp32os -Board $Board -Port $Port *> "$Ziel\bau_normal.log"
if ($LASTEXITCODE -ne 0) { Write-Host "NORMALE FIRMWARE NICHT GESCHRIEBEN (siehe $Ziel\bau_normal.log)"; exit 1 }
Write-Host "FERTIG"
