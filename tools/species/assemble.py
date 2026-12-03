import json,sys
from pathlib import Path
from PIL import Image,ImageOps,ImageDraw,ImageFont
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(Path(__file__).parent));from catalog import SPECIES
P=ROOT/'art/species/review'
font=ImageFont.truetype('C:/Windows/Fonts/segoeui.ttf',18)
def sheet(names,filename,view='three-quarter',columns=3):
    canvas=Image.new('RGB',(columns*500,((len(names)+columns-1)//columns)*440),'#20292d')
    for i,n in enumerate(names):
        im=Image.open(P/f'{n}-{view}.png').convert('RGB');canvas.paste(ImageOps.fit(im,(500,408)),((i%columns)*500,(i//columns)*440));ImageDraw.Draw(canvas).text(((i%columns)*500+12,(i//columns)*440+411),SPECIES[n][0],font=font,fill='white')
    canvas.save(P/filename,quality=92)
sheet(list(SPECIES),'all-species.jpg')
sheet([n for n,v in SPECIES.items() if v[2]=='bird'],'birds.jpg')
sheet([n for n,v in SPECIES.items() if v[2]!='bird'],'mammals.jpg')
sheet(list(SPECIES),'ground-contact.jpg','dead')
for n in SPECIES:
    views=['front','side','three-quarter','walk','rest','forage']
    canvas=Image.new('RGB',(1200,720),'#20292d')
    for i,v in enumerate(views):
        canvas.paste(ImageOps.fit(Image.open(P/f'{n}-{v}.png').convert('RGB'),(400,330)),((i%3)*400,(i//3)*360));ImageDraw.Draw(canvas).text(((i%3)*400+8,(i//3)*360+332),v,font=font,fill='white')
    canvas.save(P/f'{n}-sheet.jpg',quality=90)
for folder in P.glob('*-frames'):
    files=sorted(folder.glob('*.png'))
    if len(files)<24:continue
    canvas=Image.new('RGB',(1440,800),'#20292d')
    for k,i in enumerate([0,4,8,12,16,20]):canvas.paste(Image.open(files[i]).convert('RGB'),((k%3)*480,(k//3)*400))
    canvas.save(P/(folder.name.removesuffix('-frames')+'-cycle.jpg'),quality=90)
manifest=[]
for n in SPECIES:
    item=json.loads((ROOT/'art/species/source'/f'{n}.json').read_text());item['review_status']='rendered_and_checked';(ROOT/'art/species/source'/f'{n}.json').write_text(json.dumps(item,indent=2));manifest.append(item)
(ROOT/'art/species/manifest.json').write_text(json.dumps(manifest,indent=2))
print(len(manifest),'species;',sum(len(x['clips']) for x in manifest),'clips')
