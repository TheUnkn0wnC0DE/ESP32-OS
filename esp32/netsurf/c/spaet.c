/* ESP32-OS (Y1): Bilder erst laden, wenn sie in die Nähe der Sicht kommen
 * (<img loading="lazy">), und keine Bilder mehr laden, wenn der Heap des
 * Browsers knapp wird.
 *
 * Gemessen am Board (13.12., 20min.ch): Die dekodierten Bilder belegten nur
 * 9 KB, der Zwischenspeicher aber 4,5 MB nicht freigebbare Bilddateien –
 * NetSurf holt jedes <img> sofort, auch die 43 mit loading="lazy", und hält
 * die Dateien, solange die Seite sie nutzt. Mit 6,3 MB für Seite und Skripte
 * lief der Heap (10,6 MB) voll und die ganze Seite brach mit „zu wenig
 * Speicher“ ab.
 *
 * Jetzt (box_special.c, redraw.c, object.c als geprüfte Kopien, siehe
 * esp32/netsurf/build.rs):
 * - loading="lazy": das Bild wird gemerkt statt geholt; beim Zeichnen der
 *   Seite werden gemerkte Bilder geholt, die höchstens eine Bildschirmhöhe
 *   über oder unter der Sicht liegen (nach dem Zeichnen, über den Planer).
 * - Ist der Heap knapp (weniger als NS_BILD_RESERVE frei), werden keine
 *   Bilder mehr geholt: das Bild bleibt leer (wie ein fehlendes Bild, mit
 *   Alternativtext), die Seite selbst lädt weiter. Gemerkte Bilder werden
 *   beim nächsten Zeichnen erneut versucht.
 */
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

#include <dom/dom.h>

#include "utils/log.h"
#include "utils/nsurl.h"
#include "netsurf/misc.h"
#include "netsurf/content.h"
#include "content/content_protected.h"
#include "content/llcache.h"
#include "desktop/gui_internal.h"
#include "html/private.h"
#include "html/object.h"
#include "html/box.h"
#include "html/box_inspect.h"

#ifdef ESP_PLATFORM
#include "esp_log.h"
#endif

/* netsurf/src/lib.rs: freier Platz im Heap des Browsers (64 Bit: unbegrenzt) */
size_t ns_programm_frei(void);

#ifndef NS_BILD_RESERVE
#define NS_BILD_RESERVE (2u * 1024u * 1024u)
#endif

struct ns_spaet {
	struct ns_spaet *next;
	html_content *c;
	struct box *box;
	nsurl *url;
	content_type typen;
	bool faellig; /* in Reichweite, wird beim nächsten Planerlauf geholt */
};

static struct ns_spaet *liste;
static unsigned ns_spaet_gemerkt, ns_spaet_geholt, ns_bild_ausgelassen;

/* Reserve für Tests per Umgebung (NS_BILD_RESERVE_TEST, Byte) */
static size_t reserve(void)
{
	const char *e = getenv("NS_BILD_RESERVE_TEST");
	return e != NULL && e[0] != '\0' ? (size_t)strtoul(e, NULL, 10) : NS_BILD_RESERVE;
}

/* Y2 (Board 13.12., Wikipedia „RISC-V“ ohne JavaScript): nach dem Layout
 * waren 2 MB frei, aber kein Block über 113 KB – beim Scrollen scheiterte
 * eine Belegung von 128 KB und der Kern beendete den Browser. Jetzt hält
 * der Browser eine Notreserve von NS_NOTRESERVE am Stück im Kern
 * (kern::sys::notreserve_anlegen): scheitert eine Belegung, gibt der Kern
 * sie frei und versucht es noch einmal. Der Browser merkt das hier (aus der
 * Ereignisschleife, c/flaeche_esp32os.c), leert den Zwischenspeicher, holt
 * keine Bilder mehr und kürzt weiteres HTML (c/abruf.c), bis die Reserve
 * wieder angelegt ist. */
#ifndef NS_NOTRESERVE
#define NS_NOTRESERVE (512u * 1024u)
#endif
bool ns_notreserve_anlegen(size_t groesse); /* netsurf/src/lib.rs */
unsigned ns_notreserve_benutzt(void);

static bool reserve_da = true; /* bis zum ersten Takt: nichts bremsen */
static unsigned reserve_gesehen, reserve_runde;

void ns_notreserve_takt(void)
{
	unsigned b = ns_notreserve_benutzt();
	if (b != reserve_gesehen) {
		reserve_gesehen = b;
		reserve_da = false;
		reserve_runde = 0;
		NSLOG(netsurf, WARNING, "Notreserve gebraucht (%u-mal) – Zwischenspeicher geleert", b);
#ifdef ESP_PLATFORM
		ESP_LOGW("ns_speicher", "Notreserve gebraucht (%u-mal) – Zwischenspeicher geleert", b);
#endif
		llcache_clean(true);
	}
	/* anlegen: beim ersten Takt und nach einer Benutzung (dann nicht in
	 * jeder Runde, die Suche nach dem Block kostet) */
	if (!reserve_da || reserve_runde == 0) {
		if ((reserve_runde++ % 64) == 0)
			reserve_da = ns_notreserve_anlegen(NS_NOTRESERVE);
	}
}

/* false, solange die Reserve nach einer Benutzung fehlt */
bool ns_notreserve_da(void)
{
	return reserve_da;
}

bool ns_bild_speicher_knapp(void)
{
	bool knapp = ns_programm_frei() < reserve() || !reserve_da;
	if (knapp)
		ns_bild_ausgelassen++;
	return knapp;
}

/* <img loading="lazy">? */
bool ns_spaet_attribut(dom_node *n)
{
	dom_string *name = NULL, *wert = NULL;
	bool spaet = false;
	if (dom_string_create((const uint8_t *)"loading", 7, &name) != DOM_NO_ERR)
		return false;
	if (dom_element_get_attribute(n, name, &wert) == DOM_NO_ERR && wert != NULL) {
		spaet = dom_string_byte_length(wert) == 4 && strncasecmp(dom_string_data(wert), "lazy", 4) == 0;
		dom_string_unref(wert);
	}
	dom_string_unref(name);
	return spaet;
}

/* Bild für später merken; false nur bei Speichermangel (wie html_fetch_object) */
bool ns_spaet_merken(html_content *c, struct box *box, nsurl *url, content_type typen)
{
	struct ns_spaet *s = calloc(1, sizeof *s);
	if (s == NULL)
		return false;
	s->c = c;
	s->box = box;
	s->url = nsurl_ref(url);
	s->typen = typen;
	s->next = liste;
	liste = s;
	ns_spaet_gemerkt++;
	return true;
}

static void ns_spaet_laden(void *p)
{
	html_content *c = p;
	struct ns_spaet **z = &liste;
	while (*z != NULL) {
		struct ns_spaet *s = *z;
		if (s->c != c || !s->faellig) {
			z = &s->next;
			continue;
		}
		s->faellig = false;
		if (ns_bild_speicher_knapp()) {
			/* bleibt gemerkt, nächstes Zeichnen versucht es wieder */
			z = &s->next;
			continue;
		}
		*z = s->next;
		ns_spaet_geholt++;
		if (!html_fetch_object(c, s->url, s->box, s->typen, false))
			NSLOG(netsurf, WARNING, "spätes Bild nicht geholt: %s", nsurl_access(s->url));
		nsurl_unref(s->url);
		free(s);
	}
}

/* Beim Zeichnen von `c`: gemerkte Bilder in Reichweite der Sicht holen */
void ns_spaet_pruefen(html_content *c, const struct content_redraw_data *data, const struct rect *clip)
{
	struct ns_spaet *s;
	bool neu = false;
	float scale = data->scale > 0 ? data->scale : 1;
	int oben = (int)(clip->y0 / scale) - data->y;
	int unten = (int)(clip->y1 / scale) - data->y;
	int rand = unten - oben;
	if (rand < 200)
		rand = 200;
	for (s = liste; s != NULL; s = s->next) {
		int x, y;
		if (s->c != c || s->faellig)
			continue;
		box_coords(s->box, &x, &y);
		if (y + s->box->height + s->box->padding[BOTTOM] >= oben - rand && y <= unten + rand) {
			s->faellig = true;
			neu = true;
		}
	}
	if (neu)
		guit->misc->schedule(0, ns_spaet_laden, c);
}

/* Objekte von `c` werden freigegeben (Seite zu, neu geladen): alles
 * Gemerkte vergessen */
void ns_spaet_vergessen(html_content *c)
{
	struct ns_spaet **z = &liste;
	guit->misc->schedule(-1, ns_spaet_laden, c);
	while (*z != NULL) {
		struct ns_spaet *s = *z;
		if (s->c == c) {
			*z = s->next;
			nsurl_unref(s->url);
			free(s);
		} else {
			z = &s->next;
		}
	}
}

/* Messwerte für Tests und Board-Log: gemerkt, geholt, wegen knappen
 * Speichers ausgelassen */
void ns_spaet_stand(uint32_t *gemerkt, uint32_t *geholt, uint32_t *ausgelassen)
{
	*gemerkt = ns_spaet_gemerkt;
	*geholt = ns_spaet_geholt;
	*ausgelassen = ns_bild_ausgelassen;
}
