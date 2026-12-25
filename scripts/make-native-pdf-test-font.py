"""Generate the test-only, deliberately non-production outline fixture.

Requires fontTools only to regenerate. CI and the agent use neither Python nor
this font at runtime. It maps Japanese Unicode to geometric placeholders to
test font embedding/ToUnicode, not actual Japanese visual fidelity.
"""
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from pathlib import Path
chars=sorted(set("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz ()-・日本語部材白黒完ひらがなカタカナ長品名試験特殊ｶﾅＡＢＣ"))
order=[".notdef"]+[f"uni{ord(c):04X}" for c in chars]
fb=FontBuilder(1000,isTTF=True)
fb.setupGlyphOrder(order)
fb.setupCharacterMap({ord(c):f"uni{ord(c):04X}" for c in chars})
glyphs={}
for i,name in enumerate(order):
    pen=TTGlyphPen(None)
    if name!="uni0020":
        left=50+(i%5)*20
        pen.moveTo((left,0));pen.lineTo((550,0));pen.lineTo((550,700));pen.lineTo((left,700));pen.closePath()
    glyphs[name]=pen.glyph()
fb.setupGlyf(glyphs)
fb.setupHorizontalMetrics({g:(600,0) for g in order})
fb.setupHorizontalHeader(ascent=800,descent=-200)
fb.setupNameTable({"familyName":"FP Synthetic Test","styleName":"Regular","uniqueFontIdentifier":"FP Synthetic Test 1","fullName":"FP Synthetic Test","psName":"FPSyntheticTest"})
fb.setupOS2(sTypoAscender=800,sTypoDescender=-200,usWinAscent=800,usWinDescent=200,fsType=0)
fb.setupPost()
fb.setupMaxp()
fb.font["head"].created=fb.font["head"].modified=2082840000
target=Path(__file__).resolve().parents[1]/"tests/fixtures/native-pdf-test.ttf"
fb.save(target)
