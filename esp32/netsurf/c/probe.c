/* ESP32-OS, B1: Prüfungen der NetSurf-Parserbibliotheken (PC-Tests):
 * HTML über libhubbub in ein libdom-Dokument, CSS über libcss. */
#include <stdint.h>
#include <string.h>
#include <dom/dom.h>
#include <dom/bindings/hubbub/parser.h>
#include <libcss/libcss.h>

/* HTML parsen; liefert die Anzahl der Elemente mit Namen `tag` ("*" =
 * alle), -1 bei Fehler. */
int ns_probe_html(const uint8_t *daten, size_t laenge, const char *tag)
{
	dom_hubbub_parser_params p;
	memset(&p, 0, sizeof p);
	p.enc = NULL;
	p.fix_enc = true;
	p.enable_script = false;
	dom_hubbub_parser *parser = NULL;
	dom_document *doc = NULL;
	if (dom_hubbub_parser_create(&p, &parser, &doc) != DOM_HUBBUB_OK)
		return -1;
	dom_hubbub_error e = dom_hubbub_parser_parse_chunk(parser, daten, laenge);
	if (e == DOM_HUBBUB_OK)
		e = dom_hubbub_parser_completed(parser);
	dom_hubbub_parser_destroy(parser);
	if (e != DOM_HUBBUB_OK) {
		dom_node_unref(doc);
		return -1;
	}
	dom_string *name = NULL;
	if (dom_string_create((const uint8_t *)tag, strlen(tag), &name) != DOM_NO_ERR) {
		dom_node_unref(doc);
		return -1;
	}
	dom_nodelist *liste = NULL;
	int n = -1;
	if (dom_document_get_elements_by_tag_name(doc, name, &liste) == DOM_NO_ERR && liste) {
		uint32_t l = 0;
		if (dom_nodelist_get_length(liste, &l) == DOM_NO_ERR)
			n = (int)l;
		dom_nodelist_unref(liste);
	}
	dom_string_unref(name);
	dom_node_unref(doc);
	return n;
}

static css_error aufloesen(void *pw, const char *basis, lwc_string *rel, lwc_string **abs)
{
	(void)pw;
	(void)basis;
	*abs = lwc_string_ref(rel);
	return CSS_OK;
}

/* CSS parsen; liefert die Grösse des Stylesheets in Byte (> 0) oder einen
 * negativen libcss-Fehler. */
long ns_probe_css(const uint8_t *daten, size_t laenge)
{
	css_stylesheet_params p;
	memset(&p, 0, sizeof p);
	p.params_version = CSS_STYLESHEET_PARAMS_VERSION_1;
	p.level = CSS_LEVEL_DEFAULT;
	p.charset = "UTF-8";
	p.url = "file:///probe.css";
	p.title = "probe";
	p.resolve = aufloesen;
	css_stylesheet *s = NULL;
	css_error e = css_stylesheet_create(&p, &s);
	if (e != CSS_OK)
		return -(long)e - 1;
	e = css_stylesheet_append_data(s, daten, laenge);
	if (e != CSS_OK && e != CSS_NEEDDATA) {
		css_stylesheet_destroy(s);
		return -(long)e - 1;
	}
	e = css_stylesheet_data_done(s);
	if (e != CSS_OK) {
		css_stylesheet_destroy(s);
		return -(long)e - 1;
	}
	size_t g = 0;
	css_stylesheet_size(s, &g);
	css_stylesheet_destroy(s);
	return (long)g;
}

/* Extremtest 07.12.: Fehlerpfad der Stilauswahl (libcss select.c). Der
 * Auswahlzustand eines Knotens leiht sich den Bloom-Filter des
 * Elternknotens; scheiterte die Auswahl danach (Speichermangel), gab das
 * Aufräumen den geliehenen Filter frei. Der Elternknoten behielt den Zeiger
 * und gab ihn beim Löschen ein zweites Mal frei (Browser am Board:
 * Abstürze an zufälligen Stellen; am PC mit dem Heap des Boards ein Kreis
 * im Heap). Die Probe wählt den Stil eines Kindes, dessen Hinweise mit
 * CSS_NOMEM scheitern, und löscht danach den Elternknoten wie libdom.
 * Rückgabe: 0 = Ablauf wie erwartet, sonst die Stelle, die abwich. */
struct probe_knoten {
	struct probe_knoten *eltern;
	void *daten;
	bool hinweis_scheitert;
};
static lwc_string *probe_name;

static css_error pk_name(void *pw, void *n, css_qname *q)
{
	(void)pw;
	(void)n;
	q->ns = NULL;
	q->name = lwc_string_ref(probe_name);
	return CSS_OK;
}
static css_error pk_klassen(void *pw, void *n, lwc_string ***k, uint32_t *anzahl)
{
	(void)pw;
	(void)n;
	*k = NULL;
	*anzahl = 0;
	return CSS_OK;
}
static css_error pk_id(void *pw, void *n, lwc_string **id)
{
	(void)pw;
	(void)n;
	*id = NULL;
	return CSS_OK;
}
static css_error pk_eltern(void *pw, void *n, void **e)
{
	(void)pw;
	*e = ((struct probe_knoten *)n)->eltern;
	return CSS_OK;
}
/* :link, :visited, :hover, :active, :focus – keiner der Knoten */
static css_error pk_nein(void *pw, void *n, bool *m)
{
	(void)pw;
	(void)n;
	*m = false;
	return CSS_OK;
}
static css_error pk_hinweise(void *pw, void *n, uint32_t *anzahl, css_hint **h)
{
	(void)pw;
	*anzahl = 0;
	*h = NULL;
	return ((struct probe_knoten *)n)->hinweis_scheitert ? CSS_NOMEM : CSS_OK;
}
static css_error pk_daten_setzen(void *pw, void *n, void *d)
{
	(void)pw;
	((struct probe_knoten *)n)->daten = d;
	return CSS_OK;
}
static css_error pk_daten_holen(void *pw, void *n, void **d)
{
	(void)pw;
	*d = ((struct probe_knoten *)n)->daten;
	return CSS_OK;
}

int ns_probe_css_auswahl_fehler(void)
{
	/* Nur die Rückrufe, die die Auswahl bis zu den Hinweisen braucht (die
	 * übrigen ruft libcss bei diesem Ablauf nicht auf) */
	css_select_handler h;
	memset(&h, 0, sizeof h);
	h.handler_version = CSS_SELECT_HANDLER_VERSION_1;
	h.node_name = pk_name;
	h.node_classes = pk_klassen;
	h.node_id = pk_id;
	h.parent_node = pk_eltern;
	h.node_is_link = pk_nein;
	h.node_is_visited = pk_nein;
	h.node_is_hover = pk_nein;
	h.node_is_active = pk_nein;
	h.node_is_focus = pk_nein;
	h.node_presentational_hint = pk_hinweise;
	h.set_libcss_node_data = pk_daten_setzen;
	h.get_libcss_node_data = pk_daten_holen;

	struct probe_knoten eltern = { NULL, NULL, false };
	struct probe_knoten kind = { &eltern, NULL, true };
	css_select_ctx *ctx = NULL;
	css_select_results *ergebnis = NULL;
	css_media media;
	css_unit_ctx einheiten;
	int r = 0;
	memset(&media, 0, sizeof media);
	media.type = CSS_MEDIA_SCREEN;
	memset(&einheiten, 0, sizeof einheiten);
	if (lwc_intern_string("div", 3, &probe_name) != lwc_error_ok)
		return 1;
	if (css_select_ctx_create(&ctx) != CSS_OK) {
		lwc_string_unref(probe_name);
		return 2;
	}
	/* Auswahl für das Kind: legt die Knotendaten des Elternknotens mit
	 * seinem Bloom-Filter an, scheitert dann an den Hinweisen */
	if (css_select_style(ctx, &kind, &einheiten, &media, NULL, &h, NULL, &ergebnis) != CSS_NOMEM)
		r = 3;
	else if (eltern.daten == NULL)
		r = 4;
	else if (kind.daten != NULL)
		r = 5;
	/* Elternknoten löschen (wie libdom beim Zerstören des Knotens) */
	if (eltern.daten != NULL &&
	    css_libcss_node_data_handler(&h, CSS_NODE_DELETED, NULL, &eltern, NULL, eltern.daten) != CSS_OK && r == 0)
		r = 6;
	css_select_ctx_destroy(ctx);
	lwc_string_unref(probe_name);
	return r;
}
