"""Macht aus dem Beispielplan ein PDF im Massstab 1:50: python plan_pdf.py demo.dxf beispiel.pdf"""
import math, sys
import ezdxf
import ezdxf.path
from ezdxf import colors
from ezdxf.render.hatching import hatch_entity
from reportlab.pdfgen import canvas

doc = ezdxf.readfile(sys.argv[1])
K = 72 / 25.4 / 50  # mm in echter Grösse → Punkt bei 1:50
W, H = 841.89, 595.28  # A4 quer
OX, OY = 150, 135


def alle(l):
    for e in l:
        if e.dxftype() in ("INSERT", "DIMENSION"):
            yield from ((v, e.dxf.layer) for v in e.virtual_entities())
        else:
            yield e, e.dxf.layer


def farbe(e, layer):
    c = e.dxf.color if e.dxf.color not in (0, 256) else abs(doc.layers.get(layer).dxf.color)
    r, g, b = (0, 0, 0) if c == 7 else colors.aci2rgb(c)
    # Auf weissem Papier dunkler
    return tuple(v / 255 * (0.6 if max(r, g, b) > 200 and c != 1 else 1) for v in (r, g, b))


p = canvas.Canvas(sys.argv[2], pagesize=(W, H), pageCompression=1)
x = lambda v: OX + v * K
y = lambda v: OY + v * K
teile = sorted(alle(doc.modelspace()), key=lambda t: t[0].dxftype() != "HATCH")
for e, layer in teile:
    if layer == "0":
        layer = e.dxf.layer
    f = farbe(e, layer)
    p.setStrokeColorRGB(*f)
    p.setFillColorRGB(*f)
    p.setLineWidth(0.7 if "nde" in layer else 0.35)
    p.setDash([12, 3, 2, 3] if layer == "Achsen" else [])
    t = e.dxftype()
    if t == "LINE":
        p.line(x(e.dxf.start.x), y(e.dxf.start.y), x(e.dxf.end.x), y(e.dxf.end.y))
    elif t == "CIRCLE":
        p.circle(x(e.dxf.center.x), y(e.dxf.center.y), e.dxf.radius * K)
    elif t in ("ARC", "ELLIPSE", "LWPOLYLINE", "POLYLINE"):
        if t == "ARC" and e.dxf.extrusion.z > 0:
            c, r = e.dxf.center, e.dxf.radius * K
            p.arc(x(c.x) - r, y(c.y) - r, x(c.x) + r, y(c.y) + r, e.dxf.start_angle, (e.dxf.end_angle - e.dxf.start_angle) % 360)
            continue
        q = list(ezdxf.path.make_path(e).flattening(5))
        g = p.beginPath()
        g.moveTo(x(q[0].x), y(q[0].y))
        for v in q[1:]:
            g.lineTo(x(v.x), y(v.y))
        p.drawPath(g)
    elif t == "HATCH":
        for w in ezdxf.path.from_hatch(e):
            q = list(w.flattening(5))
            if e.dxf.solid_fill:
                g = p.beginPath()
                g.moveTo(x(q[0].x), y(q[0].y))
                for v in q[1:]:
                    g.lineTo(x(v.x), y(v.y))
                g.close()
                p.setFillColorRGB(0.55, 0.55, 0.55)
                p.drawPath(g, stroke=0, fill=1)
        if not e.dxf.solid_fill:
            for a, b in hatch_entity(e):
                p.line(x(a.x), y(a.y), x(b.x), y(b.y))
    elif t in ("TEXT", "MTEXT"):
        s = e.plain_text() if t == "TEXT" else e.plain_text().replace("\n", " ")
        h = (e.dxf.height if t == "TEXT" else e.dxf.char_height) * K / 0.716
        rot = math.radians(e.get_rotation() if t == "MTEXT" else e.dxf.rotation)
        mitte = t == "MTEXT" or e.dxf.halign
        q = e.dxf.insert if t == "MTEXT" or not e.dxf.halign else e.dxf.align_point
        p.saveState()
        p.translate(x(q.x), y(q.y))
        p.rotate(math.degrees(rot))
        p.setFont("Helvetica", h)
        unten = -0.36 * h if (t == "MTEXT" and e.dxf.attachment_point < 7) or (t == "TEXT" and e.dxf.valign == 2) else 0
        (p.drawCentredString if mitte else p.drawString)(0, unten, s)
        p.restoreState()
p.save()
