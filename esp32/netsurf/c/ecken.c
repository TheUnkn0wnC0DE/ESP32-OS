/* ESP32-OS, Browser (Y3): abgerundete Ecken (`border-radius`) und Schatten
 * (`box-shadow`).
 *
 * libcss 0.9 (NetSurf 3.11) kennt beide Eigenschaften nicht (am Board in
 * den CSS-Lücken: box-shadow 19, border-radius 9 auf einer Wikipedia-Seite).
 * Eine neue Eigenschaft in libcss hiesse Parser, Bytecode, Kaskade und
 * berechneten Stil in rund 15 Dateien von libcss umzubauen. Stattdessen
 * schreibt c/css_vorbereitung.c die Werte in Eigenschaften, die libcss
 * vollständig rechnet (Einheiten, Kaskade, :hover, @media), NetSurf aber nie
 * liest – die Mehrspalten- und Seitenumbruch-Eigenschaften (NetSurf 3.11
 * kennt kein Mehrspalten-Layout und druckt nicht; vom Autor gesetzte Werte
 * dieser Eigenschaften verwirft die Vorbereitung):
 *
 *   border-radius:  Länge → column-width, Prozent → column-count (1–100),
 *                   welche Ecken: page-break-before (oben: auto = beide,
 *                   left = nur links, right = nur rechts, avoid = keine),
 *                   page-break-after ebenso für unten.
 *   box-shadow:     column-rule-style (none = kein Schatten; dotted/dashed/
 *                   solid/double = Vorzeichen von x/y), column-gap = |x|,
 *                   column-rule-width = |y|, orphans = Unschärfe in px + 1
 *                   (orphans muss positiv sein),
 *                   column-rule-color = Farbe.
 *
 * Gezeichnet wird in der Kopie von content/handlers/html/redraw.c: der
 * Schatten vor dem Hintergrund, die Ecken nach dem Rahmen. Ecken: Zeile für
 * Zeile wird der Teil ausserhalb des Bogens mit der Farbe dahinter (der
 * Hintergrund der Vorfahren) übermalt und zwischen äusserem und innerem
 * Bogen mit der Rahmenfarbe – das Innere (Hintergrundbild) bleibt. Näherung:
 * liegt hinter der Box ein Bild, zeigen die Ecken die Hintergrundfarbe;
 * Inhalte der Box werden nicht an den Bogen geschnitten; elliptische Radien
 * (`/`) und verschiedene Radien je Ecke nehmen den grössten; Schatten nur
 * nach aussen (`inset` entfällt), ohne `spread`, mit gestufter Unschärfe.
 */
#include <math.h>
#include <stdbool.h>
#include <stdint.h>

#include <libcss/libcss.h>

#include "utils/errors.h"
#include "netsurf/types.h"
#include "netsurf/plotters.h"
#include "netsurf/plot_style.h"
#include "netsurf/css.h"
#include "html/box.h"

/* Längen der Vorbereitung in Gerätepunkte (wie redraw.c) */
static int punkte(const css_computed_style *s, const css_unit_ctx *u, css_fixed l, css_unit e, float scale)
{
	int v = FIXTOINT(css_unit_len2device_px(s, u, l, e));
	return (int)(v * scale);
}

/* NetSurf-Farbe (0xAABBGGRR, A = Durchsichtigkeit) mit Deckkraft `a`
 * (0–255) über `hinter` legen */
static colour mischen(colour c, colour hinter, unsigned a)
{
	colour aus = 0;
	int k;
	for (k = 0; k < 24; k += 8) {
		unsigned v = (c >> k) & 255, h = (hinter >> k) & 255;
		aus |= ((v * a + h * (255 - a)) / 255) << k;
	}
	return aus;
}

static void streifen(const struct redraw_context *ctx, int x0, int y0, int x1, int y1, colour c)
{
	plot_style_t st = { .fill_type = PLOT_OP_TYPE_SOLID, .fill_colour = c };
	struct rect r = { x0, y0, x1, y1 };
	if (x1 > x0 && y1 > y0)
		ctx->plot->rectangle(ctx, &st, &r);
}

/* Halbe Breite eines Kreises mit Radius `rad` in der Zeile `j` (0 = erste
 * Zeile am Rand, Mitte der Zeile) */
static int bogen(int rad, int j)
{
	double dy = rad - j - 0.5;
	if (rad <= 0 || dy >= rad)
		return 0;
	return (int)lround(sqrt((double)rad * rad - dy * dy));
}

/* Ecken: welche (Bits 1 oben links, 2 oben rechts, 4 unten rechts, 8 unten
 * links) und Radius in Gerätepunkten (auf die halbe kürzere Seite
 * begrenzt); 0 = keine */
#define OL 1
#define OR 2
#define UR 4
#define UL 8
static int ecken(const struct box *box, const css_unit_ctx *u, float scale, int w, int h, unsigned *maske)
{
	const css_computed_style *s = box->style;
	css_fixed l;
	css_unit e;
	int32_t n;
	int rad = 0, kurz = w < h ? w : h;
	if (s == NULL)
		return 0;
	if (css_computed_column_width(s, &l, &e) == CSS_COLUMN_WIDTH_SET)
		rad = punkte(s, u, l, e, scale);
	else if (css_computed_column_count(s, &n) == CSS_COLUMN_COUNT_SET && n > 0)
		rad = (int)((int64_t)n * kurz / 100);
	if (rad > kurz / 2)
		rad = kurz / 2;
	if (rad <= 0)
		return 0;
	*maske = 0;
	switch (css_computed_page_break_before(s)) {
	case CSS_PAGE_BREAK_BEFORE_LEFT: *maske |= OL; break;
	case CSS_PAGE_BREAK_BEFORE_RIGHT: *maske |= OR; break;
	case CSS_PAGE_BREAK_BEFORE_AVOID: break;
	default: *maske |= OL | OR; break;
	}
	switch (css_computed_page_break_after(s)) {
	case CSS_PAGE_BREAK_AFTER_LEFT: *maske |= UL; break;
	case CSS_PAGE_BREAK_AFTER_RIGHT: *maske |= UR; break;
	case CSS_PAGE_BREAK_AFTER_AVOID: break;
	default: *maske |= UL | UR; break;
	}
	return *maske != 0 ? rad : 0;
}

/* Fläche mit abgerundeten Ecken füllen (Schatten) */
static void rund_fuellen(const struct redraw_context *ctx, int x0, int y0, int x1, int y1, int rad, unsigned m, colour c)
{
	int j;
	if (rad > (x1 - x0) / 2)
		rad = (x1 - x0) / 2;
	if (rad > (y1 - y0) / 2)
		rad = (y1 - y0) / 2;
	if (rad < 0)
		rad = 0;
	for (j = 0; j < rad; j++) {
		int o = rad - bogen(rad, j);
		streifen(ctx, x0 + (m & OL ? o : 0), y0 + j, x1 - (m & OR ? o : 0), y0 + j + 1, c);
		streifen(ctx, x0 + (m & UL ? o : 0), y1 - j - 1, x1 - (m & UR ? o : 0), y1 - j, c);
	}
	streifen(ctx, x0, y0 + rad, x1, y1 - rad, c);
}

static colour rand_farbe(const css_computed_style *s, bool oben)
{
	css_color c = 0;
	if (oben)
		css_computed_border_top_color(s, &c);
	else
		css_computed_border_bottom_color(s, &c);
	return nscss_color_to_ns(c);
}

/* Schatten der Box (Randkante x0..x1, y0..y1) vor ihrem Hintergrund
 * zeichnen, in `clip` (dem ganzen Neuzeichenbereich). Liefert die Farbe,
 * die nach dem Schatten an den Ecken liegt (für ns_ecken_runden). */
colour ns_ecken_schatten(const struct redraw_context *ctx, const struct box *box, const css_unit_ctx *u, float scale,
			 int x0, int y0, int x1, int y1, const struct rect *clip, const struct rect *r, colour hinter)
{
	const css_computed_style *s = box->style;
	css_fixed l;
	css_unit e;
	css_color farbe = 0xff000000;
	int32_t unschaerfe = 0;
	int sx = 0, sy = 0, b, rad, stufen, k;
	unsigned maske = OL | OR | UR | UL, a;
	uint8_t art;
	css_color bg = 0;
	colour sc;
	if (s == NULL)
		return hinter;
	art = css_computed_column_rule_style(s);
	if (art != CSS_COLUMN_RULE_STYLE_DOTTED && art != CSS_COLUMN_RULE_STYLE_DASHED &&
	    art != CSS_COLUMN_RULE_STYLE_SOLID && art != CSS_COLUMN_RULE_STYLE_DOUBLE)
		return hinter;
	/* nur unter einer Box mit eigenem Hintergrund (sonst schiene der
	 * Schatten durch die Box) */
	css_computed_background_color(s, &bg);
	if (nscss_color_is_transparent(bg) && box->background == NULL)
		return hinter;
	if (css_computed_column_gap(s, &l, &e) == CSS_COLUMN_GAP_SET)
		sx = punkte(s, u, l, e, scale);
	if (css_computed_column_rule_width(s, &l, &e) == CSS_COLUMN_RULE_WIDTH_WIDTH)
		sy = punkte(s, u, l, e, scale);
	if (art == CSS_COLUMN_RULE_STYLE_DASHED || art == CSS_COLUMN_RULE_STYLE_DOUBLE)
		sx = -sx;
	if (art == CSS_COLUMN_RULE_STYLE_SOLID || art == CSS_COLUMN_RULE_STYLE_DOUBLE)
		sy = -sy;
	if (css_computed_orphans(s, &unschaerfe) != CSS_ORPHANS_SET || unschaerfe < 1)
		unschaerfe = 1;
	unschaerfe -= 1;
	/* Grenzen gegen riesige Werte (Zeichenaufwand, Überlauf b * k):
	 * Unschärfe 200, Versatz 2000 Punkte */
	if (unschaerfe > 200)
		unschaerfe = 200;
	if (sx > 2000 || sx < -2000)
		sx = sx > 0 ? 2000 : -2000;
	if (sy > 2000 || sy < -2000)
		sy = sy > 0 ? 2000 : -2000;
	b = (int)(unschaerfe * scale);
	if (css_computed_column_rule_color(s, &farbe) != CSS_COLUMN_RULE_COLOR_COLOR)
		css_computed_color(s, &farbe);
	a = farbe >> 24;
	if (a == 0)
		return hinter;
	sc = nscss_color_to_ns(farbe);
	rad = ecken(box, u, scale, x1 - x0, y1 - y0, &maske);
	if (ctx->plot->clip(ctx, clip) != NSERROR_OK)
		return hinter;
	/* Unschärfe in höchstens 6 Stufen: aussen blass, innen die volle
	 * Deckkraft */
	stufen = b < 6 ? b : 6;
	for (k = 0; k <= stufen; k++) {
		int d = stufen > 0 ? b - (b * k) / stufen - b / 2 : 0;
		unsigned ak = stufen > 0 ? a * (k + 1) / (stufen + 1) : a;
		rund_fuellen(ctx, x0 + sx - d, y0 + sy - d, x1 + sx + d, y1 + sy + d, rad + (d > 0 ? d : 0),
			     maske, mischen(sc, hinter, ak));
	}
	ctx->plot->clip(ctx, r);
	/* an den Ecken liegt jetzt etwa der halbe Schatten */
	return mischen(sc, hinter, a / 2);
}

/* Nach Hintergrund und Rahmen: Ecken ausserhalb des Bogens mit `hinter`
 * übermalen, den Rahmen dem Bogen folgen lassen. Randkante x0..x1,
 * y0..y1, Rahmenbreiten oben/rechts/unten/links in Gerätepunkten; die
 * Zeichenfläche ist schon auf `r` beschnitten. */
void ns_ecken_runden(const struct redraw_context *ctx, const struct box *box, const css_unit_ctx *u, float scale,
		     int x0, int y0, int x1, int y1, int bo, int br, int bu, int bl, colour hinter)
{
	unsigned maske = 0;
	int rad = ecken(box, u, scale, x1 - x0, y1 - y0, &maske), j;
	colour ro, ru;
	if (rad <= 0)
		return;
	ro = rand_farbe(box->style, true);
	ru = rand_farbe(box->style, false);
	for (j = 0; j < rad; j++) {
		int aussen = rad - bogen(rad, j);
		/* innerer Bogen (gleiche Mitte, Radius minus der breiteren der
		 * beiden Rahmenseiten): Zeile j des äusseren ist Zeile j - w des
		 * inneren; oberhalb davon (im Rahmenstreifen) ist alles Rahmen */
		int wol = bl > bo ? bl : bo, wor = br > bo ? br : bo;
		int wul = bl > bu ? bl : bu, wur = br > bu ? br : bu;
		int il = rad - bogen(rad - wol, j - wol);
		int ir = rad - bogen(rad - wor, j - wor);
		int iul = rad - bogen(rad - wul, j - wul);
		int iur = rad - bogen(rad - wur, j - wur);
		if (maske & OL) {
			streifen(ctx, x0, y0 + j, x0 + aussen, y0 + j + 1, hinter);
			if (bo > 0 || bl > 0)
				streifen(ctx, x0 + aussen, y0 + j, x0 + (il > aussen ? il : aussen), y0 + j + 1, ro);
		}
		if (maske & OR) {
			streifen(ctx, x1 - aussen, y0 + j, x1, y0 + j + 1, hinter);
			if (bo > 0 || br > 0)
				streifen(ctx, x1 - (ir > aussen ? ir : aussen), y0 + j, x1 - aussen, y0 + j + 1, ro);
		}
		if (maske & UL) {
			streifen(ctx, x0, y1 - j - 1, x0 + aussen, y1 - j, hinter);
			if (bu > 0 || bl > 0)
				streifen(ctx, x0 + aussen, y1 - j - 1, x0 + (iul > aussen ? iul : aussen), y1 - j, ru);
		}
		if (maske & UR) {
			streifen(ctx, x1 - aussen, y1 - j - 1, x1, y1 - j, hinter);
			if (bu > 0 || br > 0)
				streifen(ctx, x1 - (iur > aussen ? iur : aussen), y1 - j - 1, x1 - aussen, y1 - j, ru);
		}
	}
}
