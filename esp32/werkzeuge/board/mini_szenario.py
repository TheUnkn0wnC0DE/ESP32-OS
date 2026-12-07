"""Mini-Ablauf: Szenario N des Extremtests R-mal hintereinander.
Aufruf: python -I mini_szenario.py <autopilot.txt> <ziel> <N> <R>"""
import sys, os
quelle, ziel, n, r = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
s = open(quelle, encoding='utf-8').read().strip().split(',')
i = [k for k, e in enumerate(s) if f'!log szenario {n} ' in e][0]
j = [k for k, e in enumerate(s) if f'!log szenario {n+1} ' in e][0]
ev = s[i:j]
name = ev[0].split('!log szenario ')[1].split(' ', 1)[1]
t0 = int(ev[0].split(':')[0])
dauer = int(s[j].split(':')[0]) - t0
aus = ['25000:0:0:9']; t = 26000; p = 900; f = 0; erw = []
for k in range(r):
    for e in ev:
        ms, rest = e.split(':', 1)
        tt = t + int(ms) - t0
        if rest.startswith('!pruef'): rest = f'!pruef {p}'; p += 1
        elif rest.startswith('!foto'): rest = f'!foto {f}'; f += 1
        elif rest.startswith('!log szenario'): rest = f'!log szenario {k+1} {name}'
        aus.append(f'{tt}:{rest}')
    erw.append(f'szenario {k+1} {name} {dauer//1000} s\n')
    t += dauer
os.makedirs(ziel, exist_ok=True)
open(ziel + '/extrem_autopilot.txt', 'w', encoding='utf-8').write(','.join(aus) + ',\n')
open(ziel + '/extrem_ende_ms.txt', 'w').write(str(t + 30000))
open(ziel + '/extrem_erwartung.txt', 'w', encoding='utf-8').write(f'# Mini Szenario {n} x{r}\n' + ''.join(erw))
print(len(aus), t, name)
