"""Bedient die fertige LumenArch.exe wie ein Mensch und macht Bilder davon."""
import ctypes, ctypes.wintypes as W, os, pathlib, shutil, subprocess, sys, time
import psutil, pyautogui as pg, pyperclip
from PIL import Image, ImageGrab

EXE, CHECK, DATEN, BILDER = (pathlib.Path(a).resolve() for a in sys.argv[1:5])
BILDER.mkdir(parents=True, exist_ok=True)
U = ctypes.windll.user32
ctypes.windll.shcore.SetProcessDpiAwareness(2)
pg.PAUSE, pg.FAILSAFE = 0.12, False
LAGER = pathlib.Path(os.environ["APPDATA"]) / "Lumen Arch"
fehler = []


def pruefe(name, ok, mehr=""):
    print(("ok      " if ok else "FEHLER  ") + name, mehr, flush=True)
    if not ok:
        fehler.append(name)


class DEVMODE(ctypes.Structure):
    _fields_ = [("name", W.WCHAR * 32), ("a", W.WORD * 2), ("size", W.WORD), ("extra", W.WORD), ("fields", W.DWORD), ("b", ctypes.c_byte * 16), ("c", ctypes.c_short * 5),
                ("form", W.WCHAR * 32), ("log", W.WORD), ("bpp", W.DWORD), ("w", W.DWORD), ("h", W.DWORD), ("flags", W.DWORD), ("freq", W.DWORD), ("d", W.DWORD * 8)]


def aufloesung(w, h):
    d = DEVMODE(size=ctypes.sizeof(DEVMODE), fields=0x180000, w=w, h=h)
    r = U.ChangeDisplaySettingsW(ctypes.byref(d), 0)
    time.sleep(2)
    print("Auflösung", w, h, "→", r, pg.size(), flush=True)
    return r == 0


def fenster():
    r = []

    @ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def f(h, _):
        t = ctypes.create_unicode_buffer(300)
        U.GetWindowTextW(h, t, 300)
        p = W.DWORD()
        U.GetWindowThreadProcessId(h, ctypes.byref(p))
        if U.IsWindowVisible(h) and t.value.endswith("Lumen Arch") and psutil.Process(p.value).name() == EXE.name:
            r.append((h, t.value))
        return True

    U.EnumWindows(f, 0)
    return r[0] if r else (0, "")


class Programm:
    def __init__(self, *dateien, w=1360, h=860):
        t = time.time()
        self.p = subprocess.Popen([str(EXE), *map(str, dateien)])
        while not fenster()[0]:
            assert self.p.poll() is None, f"Programm beendet mit {self.p.returncode}"
            assert time.time() - t < 60, "kein Fenster"
            time.sleep(0.02)
        self.h = fenster()[0]
        print(f"Fenster nach {(time.time() - t) * 1000:.0f} ms", flush=True)
        self.groesse(w, h)

    def groesse(self, w, h, x=60, y=20):
        a, b = W.RECT(), W.RECT()
        U.GetWindowRect(self.h, ctypes.byref(a))
        U.GetClientRect(self.h, ctypes.byref(b))
        dw, dh = (a.right - a.left) - b.right, (a.bottom - a.top) - b.bottom
        U.SetWindowPos(self.h, 0, x, y, w + dw, h + dh, 0x40)
        U.SetForegroundWindow(self.h)
        time.sleep(1)

    def pos(self, x, y):
        p = W.POINT(0, 0)
        U.ClientToScreen(self.h, ctypes.byref(p))
        return p.x + x, p.y + y

    def klick(self, x, y, knopf="left"):
        pg.moveTo(*self.pos(x, y))
        time.sleep(0.12)
        pg.click(button=knopf)
        time.sleep(0.35)

    def zeig(self, x, y):
        pg.moveTo(*self.pos(x, y))
        time.sleep(0.5)

    def titel(self):
        return fenster()[1]

    def warte(self, text, sek=60):
        t = time.time()
        while text not in self.titel() and time.time() - t < sek:
            time.sleep(0.05)
        time.sleep(1.5)

    def bild(self, name, warten=1.0):
        time.sleep(warten)
        x, y = self.pos(0, 0)
        b = W.RECT()
        U.GetClientRect(self.h, ctypes.byref(b))
        i = ImageGrab.grab((x - 1, y - 32, x + b.right + 1, y + b.bottom + 1))
        i.save(BILDER / f"{name}.png")
        return i

    def schluss(self):
        U.PostMessageW(self.h, 0x10, 0, 0)
        try:
            pruefe("sauber beendet", self.p.wait(20) == 0)
        except subprocess.TimeoutExpired:
            self.p.kill()
            pruefe("sauber beendet", False)
        time.sleep(1)


def taste(*k):
    pg.hotkey(*k)
    time.sleep(0.5)


def dateifenster(pfad):
    time.sleep(2.5)
    pyperclip.copy(str(pfad))
    pg.hotkey("ctrl", "v")
    time.sleep(0.5)
    pg.press("enter")
    time.sleep(1.5)


def zustand(name):
    """Gespeicherter Zustand eines Plans aus der Liste."""
    for z in (LAGER / "index.txt").read_text("utf-8").splitlines():
        t = z.split("\t")
        if t[2] == name:
            return "\n".join(f.read_text("utf-8", "replace") for f in (LAGER / "plans").glob(t[0] + "*") if f.suffix not in (".dxf", ".png", ".jpg", ".rgba"))
    return ""


def gleich(a, b):
    a, b = a.convert("RGB"), b.convert("RGB")
    p, q = a.tobytes(), b.tobytes()
    return a.size == b.size and sum(x != y for x, y in zip(p[::7], q[::7])) / (len(p) / 7) < 0.002


MENUE = (1324, 25)
shutil.rmtree(LAGER, ignore_errors=True)
aufloesung(1920, 1080)
pg.hotkey("win", "d")
time.sleep(1)

# ---------------------------------------------------------------- Beispielplan
a = Programm()
a.bild("01-startseite")
a.klick(560, 350)
a.warte("Beispielplan")
ganz = a.bild("02-beispielplan")
taste("d")
a.klick(380, 280)
a.zeig(700, 300)
a.bild("03-distanz-laufend")
a.klick(700, 300)
a.bild("04-distanz", 0.3)
taste("v")
a.zeig(620, 430)
for _ in range(6):
    pg.scroll(120)
a.bild("05-mausrad-zoom", 4)
x, y = a.pos(620, 430)
pg.moveTo(x, y)
pg.mouseDown(button="middle")
pg.moveTo(x + 220, y + 120, 0.6)
pg.mouseUp(button="middle")
a.bild("06-verschoben")
taste("home")
a.zeig(1100, 840)
taste("f")
for p in [(390, 145), (715, 145), (715, 590), (390, 590)]:
    a.klick(*p)
a.bild("07-flaeche-laufend")
a.klick(600, 400, "right")
taste("w")
for p in [(390, 590), (390, 145), (715, 145)]:
    a.klick(*p)
taste("k")
for p in [(375, 700), (480, 700), (603, 700)]:
    a.klick(*p)
pg.press("enter")
a.bild("08-kette-und-winkel")
taste("o")
a.klick(515, 480)
a.bild("09-objekt")
taste("v")
taste("m")
a.bild("10-messungen")
z = zustand("Beispielplan")
pruefe("vier Messungen gespeichert", z.count("\nm=") == 4, repr(z[:900]))
taste("ctrl", "c")
pruefe("Messungen kopiert", "Fläche" in pyperclip.paste(), repr(pyperclip.paste()))
taste("m")
taste("e")
a.klick(1130, 325)
a.bild("11-ebene-aus")
a.klick(1130, 325)
taste("e")
taste("h")
a.bild("12-hell", 4)
taste("h")
a.klick(*MENUE)
a.bild("13-menue")
a.klick(1180, 188)
a.bild("14-einheit", 2)
a.klick(683, 615)
time.sleep(1)
a.klick(380, 280)
a.klick(700, 300)
time.sleep(1)
pg.write("4.7 m", interval=0.05)
a.bild("14b-kalibrieren", 1.5)
pg.press("enter")
a.bild("14c-kalibriert")
f = float(zustand("Beispielplan").split("factor=")[1].split()[0])
pruefe("kalibriert", 1.01 < f < 1.04, f)
taste("ctrl", "s")
ziel = DATEN / "gespeichert.dxf"
dateifenster(ziel)
a.bild("15-dxf-gespeichert", 0.5)
pruefe("DXF gespeichert", ziel.exists() and ziel.stat().st_size > 1000)
taste("f1")
a.bild("16-tasten", 2.5)
taste("esc")
pruefe("Esc schliesst nur das Fenster", a.p.poll() is None)

# ---------------------------------------------------------------- PDF, Scan, DWG in weiteren Reitern
taste("ctrl", "o")
time.sleep(1)
ImageGrab.grab().save(BILDER / "17-dateiauswahl.png")
dateifenster(DATEN / "Wohnung 1-50.pdf")
a.bild("18-pdf-optionen", 3)
pg.press("enter")
a.warte("Wohnung 1-50 –")
a.bild("19-pdf-als-dxf")
taste("ctrl", "o")
dateifenster(DATEN / "scan.pdf")
a.bild("20-scan-optionen", 3)
pg.press("enter")
a.warte("scan –")
time.sleep(2)
taste("d")
a.klick(400, 300)
a.klick(800, 300)
a.bild("21-scan-gemessen", 3)
pruefe("im Scan gemessen", zustand("scan").count("\nm=") == 1, repr(zustand("scan")))
taste("v")
taste("ctrl", "o")
dateifenster(DATEN / "sample_AC1032.dwg")
a.warte("sample")
a.bild("22-dwg", 2)
a.klick(117, 831)
a.bild("23-layout", 2)
a.klick(*MENUE)
time.sleep(1)
a.klick(1180, 313)
a.bild("24-dateiinfo", 2)
taste("esc")
taste("ctrl", "s")
ziel = DATEN / "aus_dwg.dxf"
dateifenster(ziel)
time.sleep(1)
pruefe("DWG als DXF gespeichert", ziel.exists() and ziel.stat().st_size > 10000)
taste("ctrl", "tab")
a.bild("25-startseite-voll")
pruefe("Strg+Tab zur Startseite", a.titel() == "Lumen Arch", a.titel())
taste("ctrl", "tab")
pruefe("Strg+Tab zum ersten Reiter", a.titel().startswith("Beispielplan"), a.titel())

# ---------------------------------------------------------------- Drag-and-drop aus dem Explorer
ordner = DATEN / "ziehen"
ordner.mkdir(exist_ok=True)
shutil.copy(DATEN / "gespeichert.dxf", ordner / "gezogen.dxf")
a.groesse(900, 700, 900, 100)
subprocess.Popen(["explorer", str(ordner)])
time.sleep(6)
e = U.FindWindowW("CabinetWClass", None)
U.SetWindowPos(e, 0, 20, 100, 820, 700, 0x40)
U.SetForegroundWindow(e)
time.sleep(2)
taste("ctrl", "a")
ImageGrab.grab().save(BILDER / "26-explorer.png")
try:
    from pywinauto import Desktop
    f = Desktop(backend="uia").window(handle=e).child_window(title_re="gezogen.*", control_type="ListItem").rectangle()
    pg.moveTo(f.left + 40, (f.top + f.bottom) // 2)
except Exception as x:
    print("Datei im Explorer nicht gefunden:", x)
    pg.moveTo(330, 330)
pg.mouseDown()
pg.moveRel(30, 10, 0.4)
zx, zy = a.pos(450, 400)
pg.moveTo(zx, zy, 1.2)
pg.moveRel(8, 8, 0.4)
time.sleep(0.6)
ImageGrab.grab().save(BILDER / "27-ziehen.png")
pg.mouseUp()
time.sleep(3)
ImageGrab.grab().save(BILDER / "28-abgelegt.png")
pruefe("neue Datei ohne fremde Messungen", "\nm=" not in zustand("sample_AC1032.dwg"), repr(zustand("sample_AC1032.dwg")))
pruefe("Drag-and-drop", a.titel().startswith("gezogen"), a.titel())
U.PostMessageW(e, 0x10, 0, 0)
a.groesse(1360, 860)

# ---------------------------------------------------------------- Ruhe: kein Verbrauch ohne Bewegung
time.sleep(4)
q = psutil.Process(a.p.pid)
q.cpu_percent()
time.sleep(4)
last = q.cpu_percent()
netz = q.net_connections() if hasattr(q, "net_connections") else q.connections()
pruefe("ruht, wenn nichts passiert", last < 5, f"{last:.1f} % CPU, {q.memory_info().rss / 1e6:.0f} MB Speicher")
pruefe("keine Netzwerkverbindung", not netz, netz)
a.schluss()

# ---------------------------------------------------------------- Neustart: alles noch da, kaputte Dateien
(DATEN / "kaputt.dwg").write_bytes((DATEN / "sample_AC1032.dwg").read_bytes()[:60000])
(DATEN / "Grundriss Čačić.dxf").write_bytes((DATEN / "gespeichert.dxf").read_bytes())
a = Programm(DATEN / "Grundriss Čačić.dxf")
a.warte("Grundriss")
a.bild("29-umlaute")
pg.hotkey("ctrl", "w")
time.sleep(1)
a.bild("30-startseite-neu")
taste("ctrl", "o")
dateifenster(DATEN / "kaputt.dwg")
a.bild("31-kaputt", 3)
taste("esc")
pruefe("kaputte Datei bleibt nicht offen", a.titel() == "Lumen Arch", a.titel())
pruefe("lebt nach kaputter Datei", a.p.poll() is None)

# ---------------------------------------------------------------- 300'000 Linien
t = time.time()
taste("ctrl", "o")
dateifenster(DATEN / "gross.dxf")
a.warte("gross")
taste("f12")
a.bild("32-gross", 6)
a.klick(*MENUE)
a.klick(1180, 313)
a.bild("33-gross-info", 2)
a.klick(570, 548)
a.bild("33-gross-tempo", 45)
pruefe("grosser Plan ohne fremde Messungen", "\nm=" not in zustand("gross.dxf"), repr(zustand("gross.dxf")))
print(f"Speicher mit grossem Plan: {psutil.Process(a.p.pid).memory_info().rss / 1e6:.0f} MB")
taste("esc")
a.zeig(700, 400)
for _ in range(12):
    pg.scroll(120)
a.bild("34-gross-gezoomt", 4)
a.schluss()

# ---------------------------------------------------------------- 4K
if aufloesung(3840, 2160):
    a = Programm(DATEN / "sample_AC1032.dwg", w=3600, h=1900)
    a.warte("sample")
    a.bild("35-4k", 4)
    a.schluss()
    aufloesung(1920, 1080)
else:
    print("4K gibt es auf dieser Maschine nicht")

print("FEHLER:" if fehler else "Alles in Ordnung", *fehler, sep="\n  ")
sys.exit(bool(fehler))
