"""Original Relay icon: two opposing arrows. Build-time only; no network.

Requires Pillow; the resulting PNG is checked in so builds do not need Python
packages. This script documents how the source-controlled icon was produced.
"""
import json
from pathlib import Path
from PIL import Image, ImageDraw

root = Path(__file__).resolve().parent.parent / 'Relay/Assets.xcassets'
folder = root / 'AppIcon.appiconset'
folder.mkdir(parents=True, exist_ok=True)
image = Image.new('RGB', (2048, 2048), '#5865f2')
draw = ImageDraw.Draw(image)
draw.polygon([(430, 640), (1210, 640), (1040, 470), (1180, 330), (1610, 760), (1180, 1190), (1040, 1050), (1210, 880), (430, 880)], fill='white')
draw.polygon([(1618, 1408), (838, 1408), (1008, 1578), (868, 1718), (438, 1288), (868, 858), (1008, 998), (838, 1168), (1618, 1168)], fill='white')
image.resize((1024, 1024), Image.Resampling.LANCZOS).save(folder / 'Relay.png')
(folder / 'Contents.json').write_text(json.dumps({'images':[{'filename':'Relay.png','idiom':'universal','platform':'ios','size':'1024x1024'}], 'info':{'author':'Relay','version':1}},indent=2)+'\n',encoding='utf-8',newline='\n')
(root / 'Contents.json').write_text('{"info":{"author":"Relay","version":1}}\n',encoding='utf-8',newline='\n')
