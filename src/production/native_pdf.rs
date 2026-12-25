// Native vector PDF renderer. No Office, shell or network dependency.
// This module handles generation only; submission remains in engine.rs.
use super::{Config,Job,native_pdf_layout::{Mapping,FontSpec,Field,Align,Vertical,page_fields}};
use lopdf::{dictionary,Dictionary,Document,LoadOptions,Object,ObjectId,Stream};
use sha2::{Digest,Sha256};
use std::{collections::BTreeMap,fs,io::{Read,Write},path::{Path,PathBuf}};
use std::fmt::Write as _;
use ttf_parser::{Face,Permissions,GlyphId};
use subsetter::{subset,GlyphRemapper};

const MAX_TEMPLATE:usize=16*1024*1024;
const MAX_FONT:usize=40*1024*1024;
const MAX_DECODED:usize=32*1024*1024;
const REGULAR:&str="FPR";
const BOLD:&str="FPB";
fn err(e:impl std::fmt::Display)->String{format!("Native PDF: {e}")}
fn read_bounded(path:&Path,max:usize)->Result<Vec<u8>,String>{
    let mut file=fs::File::open(path).map_err(err)?;
    if !file.metadata().map_err(err)?.is_file(){return Err(err("通常のファイルが必要です"))}
    let mut data=Vec::new();
    (&mut file).take(max as u64+1).read_to_end(&mut data).map_err(err)?;
    if data.len()>max{return Err(err("ファイルサイズが上限を超えています"))}
    Ok(data)
}
fn inherited(doc:&Document,mut page:ObjectId,key:&[u8])->Result<Option<Object>,String>{
    for _ in 0..32{
        let d=doc.get_dictionary(page).map_err(err)?;
        if let Ok(o)=d.get(key){return Ok(Some(doc.dereference(o).map_err(err)?.1.clone()))}
        if let Ok(parent)=d.get(b"Parent"){page=parent.as_reference().map_err(err)?;}
        else{return Ok(None)}
    }
    Err(err("無効なページ階層"))
}
fn box_values(o:&Object)->Result<[f64;4],String>{
    let a=o.as_array().map_err(err)?;
    if a.len()!=4{return Err(err("無効なページサイズ"))}
    let v=[a[0].as_float_f64().map_err(err)?,a[1].as_float_f64().map_err(err)?,
        a[2].as_float_f64().map_err(err)?,a[3].as_float_f64().map_err(err)?];
    if v.iter().any(|x|!x.is_finite()){return Err(err("無効なページサイズ"))}Ok(v)
}
fn font_path(base:&Path,spec:&FontSpec)->PathBuf{
    let p=Path::new(&spec.path);if p.is_absolute(){p.to_owned()}else{base.join(p)}
}
struct Font {data:Vec<u8>,index:u32}
impl Font{
    fn load(base:&Path,spec:&FontSpec)->Result<Self,String>{
        let font=Self{data:read_bounded(&font_path(base,spec),MAX_FONT)?,index:spec.index};
        let f=font.face()?;
        if f.tables().glyf.is_none()||f.is_variable() {
            return Err(err("静的 TrueType（TTF/TTC）フォントを指定してください"))
        }
        if !matches!(f.permissions(),Some(Permissions::Installable|Permissions::PreviewAndPrint|Permissions::Editable))
            ||!f.is_outline_embedding_allowed()||!f.is_subsetting_allowed(){
            return Err(err("このフォントは PDF へのアウトライン埋め込み・サブセット化が許可されていません"))
        }
        Ok(font)
    }
    fn face(&self)->Result<Face<'_>,String>{Face::parse(&self.data,self.index).map_err(|_|err("フォントを読み込めません"))}
}

// Only a static one-page blank template is accepted. Use the original
// page operators/resources inside a Form XObject: vector paths and embedded
// template text remain vector, and the overlay has independent graphics state.
pub struct NativePdf{
    template:Document,
    background:Vec<u8>,
    resources:Dictionary,
    group:Option<Object>,
    width:f64,height:f64,
    mapping:Mapping,
    regular:Font,
    bold:Option<Font>,
}
impl NativePdf{
    pub fn load(c:&Config)->Result<Self,String>{
        Self::load_paths(&c.path(&c.pdf_template_path),&c.path(&c.pdf_mapping_path))
    }
    pub fn load_paths(pdf:&Path,mapping:&Path)->Result<Self,String>{
        let bytes=read_bounded(pdf,MAX_TEMPLATE)?;
        let map:Mapping=serde_json::from_slice(&read_bounded(mapping,256*1024)?).map_err(err)?;
        if format!("{:x}",Sha256::digest(&bytes))!=map.template_sha256.to_ascii_lowercase(){
            return Err(err("PDF 原紙とマッピングの SHA-256 が一致しません"))
        }
        let doc=Document::load_mem_with_options(&bytes,LoadOptions{max_decompressed_size:Some(MAX_DECODED),..Default::default()}).map_err(err)?;
        if doc.is_encrypted(){return Err(err("暗号化された原紙は使用できません"))}
        // lopdf 0.48 returns ObjectId directly; reserve ample ID headroom
        // before cloning a template for at most 100 pages and two fonts.
        if doc.max_id>u32::MAX-512{return Err(err("PDFのオブジェクト番号が大きすぎます"))}
        let cat=doc.catalog().map_err(err)?;
        for key in [b"AcroForm".as_slice(),b"OpenAction",b"AA",b"Names"]{
            if cat.has(key){return Err(err("操作・フォーム付き PDF は使用できません。静的原紙を保存してください"))}
        }
        let pages=doc.get_pages();
        if pages.len()!=1{return Err(err("原紙は A4 の 1 ページで保存してください"))}
        let page=*pages.values().next().unwrap();
        let page_dict=doc.get_dictionary(page).map_err(err)?;
        if page_dict.has(b"Annots")||page_dict.has(b"AA")||page_dict.has(b"UserUnit"){
            return Err(err("注釈・特殊ページ設定のない PDF 原紙が必要です"))
        }
        if let Some(r)=inherited(&doc,page,b"Rotate")?{
            if r.as_i64().map_err(err)?.rem_euclid(360)!=0{return Err(err("回転済み PDF は向きを直して保存してください"))}
        }
        let media=box_values(&inherited(&doc,page,b"MediaBox")?.ok_or_else(||err("MediaBox なし"))?)?;
        let [x,y,w,h]=media;
        if x.abs()>0.01||y.abs()>0.01||!((w-595.276).abs()<2.0&&(h-841.89).abs()<2.0||(h-595.276).abs()<2.0&&(w-841.89).abs()<2.0){
            return Err(err("原紙は原点 (0,0) の A4（縦または横）にしてください"))
        }
        if let Some(crop)=inherited(&doc,page,b"CropBox")?{
            if box_values(&crop)?.iter().zip(media).any(|(a,b)|(a-b).abs()>0.01){return Err(err("CropBox と MediaBox が異なります"))}
        }
        map.validate(w,h)?;
        let resources=inherited(&doc,page,b"Resources")?.map(|o|o.as_dict().cloned().map_err(err)).transpose()?.unwrap_or_default();
        let group=page_dict.get(b"Group").ok().cloned();
        let background=doc.get_page_content_with_limit(page,MAX_DECODED).map_err(err)?;
        let base=mapping.parent().unwrap_or_else(||Path::new("."));
        let regular=Font::load(base,&map.regular)?;
        let bold=map.bold.as_ref().map(|f|Font::load(base,f)).transpose()?;
        Ok(Self{template:doc,background,resources,group,width:w,height:h,mapping:map,regular,bold})
    }
    fn face(&self,bold:bool)->Result<Face<'_>,String>{
        if bold{self.bold.as_ref().ok_or_else(||err("太字フォントがありません"))?.face()}else{self.regular.face()}
    }
    // All actual content is checked before the first submission, bounded to
    // one chunk at a time (no all-copies PDF allocation).
    pub fn preflight(&self,j:&Job,per:usize)->Result<(),String>{
        j.check()?;
        if per==0{return Err(err("invalid chunk size"))}
        let chunks=j.cards.len().div_ceil(per).max(1);
        for copy in 0..j.copies{
            for chunk in 0..chunks{
                let part=j.part(chunk*per,per,copy);
                let nums=j.label_numbers_for_part(chunk*per,per,copy);
                let pages=page_fields(&part,&nums,&self.mapping)?;
                for page in pages{
                    for (key,text) in page{
                        if text.is_empty(){continue}
                        let field=self.mapping.fields.get(&key).ok_or_else(||err("missing field"))?;
                        layout(&self.face(field.bold)?,field,&text).map_err(|e|format!("{key}: {e}"))?;
                    }
                }
            }
        }
        Ok(())
    }
    pub fn export(&self,part:&Job,numbers:&[usize],output:&Path)->Result<(),String>{
        let pages=page_fields(part,numbers,&self.mapping)?;
        if pages.len()>100{return Err(err("最大ページ数を超えています"))}
        let mut chars=[BTreeMap::new(),BTreeMap::new()];
        for page in &pages{
            for (key,text) in page{
                if text.is_empty(){continue}
                let f=self.mapping.fields.get(key).ok_or_else(||err("missing field"))?;
                let face=self.face(f.bold)?;
                layout(&face,f,text).map_err(|e|format!("{key}: {e}"))?;
                let set=&mut chars[usize::from(f.bold)];
                for c in text.chars(){
                    if !set.contains_key(&c){
                        let cid=u16::try_from(set.len()+1).map_err(|_|err("文字種類が多すぎます"))?;
                        set.insert(c,cid);
                    }
                }
            }
        }
        let mut doc=self.template.clone();
        // New catalog and page tree retain only background resources and
        // generated content. Do not keep original document actions/metadata.
        let mut form=dictionary!{"Type"=>"XObject","Subtype"=>"Form","FormType"=>1,
            "BBox"=>vec![0.into(),0.into(),Object::Real(self.width),Object::Real(self.height)],
            "Resources"=>self.resources.clone()};
        if let Some(g)=&self.group{form.set("Group",g.clone());}
        let form_id=stream(&mut doc,form,self.background.clone())?;
        let mut fonts=Dictionary::new();
        if !chars[0].is_empty(){fonts.set(REGULAR,embed(&mut doc,&self.regular,&chars[0],"FPNativeRegular")?);}
        if !chars[1].is_empty(){fonts.set(BOLD,embed(&mut doc,self.bold.as_ref().ok_or_else(||err("太字フォントがありません"))?,&chars[1],"FPNativeBold")?);}
        let shared=doc.add_object(dictionary!{"XObject"=>dictionary!{"BG"=>form_id},"Font"=>fonts});
        let root_pages=doc.new_object_id();
        let mut kids=Vec::new();
        for page in pages{
            let mut ops=String::from("q /BG Do Q\n");
            for (key,text) in page{
                if text.is_empty(){continue}
                let field=&self.mapping.fields[&key];
                let face=self.face(field.bold)?;
                let l=layout(&face,field,&text).map_err(|e|format!("{key}: {e}"))?;
                let font=if field.bold{BOLD}else{REGULAR};
                let matrix=match field.rotation{0=>[1.,0.,0.,1.,field.x+l.x,field.y+l.y],
                    90=>[0.,1.,-1.,0.,field.x+field.width-l.y,field.y+l.x],
                    180=>[-1.,0.,0.,-1.,field.x+field.width-l.x,field.y+field.height-l.y],
                    270=>[0.,-1.,1.,0.,field.x+l.y,field.y+field.height-l.x],_=>unreachable!()};
                write!(&mut ops,"q 0 g BT /{font} {:.5} Tf {:.5} {:.5} {:.5} {:.5} {:.5} {:.5} Tm <",
                    l.size,matrix[0],matrix[1],matrix[2],matrix[3],matrix[4],matrix[5]).unwrap();
                for c in text.chars(){write!(&mut ops,"{:04X}",chars[usize::from(field.bold)][&c]).unwrap();}
                ops.push_str("> Tj ET Q\n");
            }
            let contents=stream(&mut doc,Dictionary::new(),ops.into_bytes())?;
            let id=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>root_pages,
                "MediaBox"=>vec![0.into(),0.into(),Object::Real(self.width),Object::Real(self.height)],
                "Resources"=>shared,"Contents"=>contents});
            kids.push(Object::Reference(id));
        }
        doc.objects.insert(root_pages,Object::Dictionary(dictionary!{"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids}));
        let catalog=doc.add_object(dictionary!{"Type"=>"Catalog","Pages"=>root_pages});
        doc.trailer=dictionary!{"Root"=>catalog};
        doc.prune_objects();
        // Never overwrite an existing PDF. Cleanup only a partial file we
        // created if serialization failed; engine validates header before print.
        let file=fs::OpenOptions::new().write(true).create_new(true).open(output).map_err(err)?;
        // lopdf emits many small writes. Flush a bounded buffer before a
        // successful return; never pass an incomplete output to Sumatra.
        let mut writer=std::io::BufWriter::with_capacity(64*1024,file);
        let result=doc.save_to(&mut writer).map_err(err).and_then(|_|writer.flush().map_err(err));
        drop(writer);
        if result.is_err(){let _=fs::remove_file(output);}
        result
    }
}
fn stream(doc:&mut Document,dict:Dictionary,bytes:Vec<u8>)->Result<ObjectId,String>{
    let mut s=Stream::new(dict,bytes);
    s.compress().map_err(err)?;
    Ok(doc.add_object(s))
}
fn glyph(face:&Face<'_>,c:char)->Result<GlyphId,String>{
    // No replacement glyph: do not generate incorrect production labels.
    if c.is_control(){return Err(err("制御文字・改行は未対応です"))}
    face.glyph_index(c).filter(|g|g.0!=0)
        .ok_or_else(||err(format!("フォントに U+{:04X} がありません",c as u32)))
}
fn scaled(face:&Face<'_>,n:f64)->f64{n*1000./f64::from(face.units_per_em())}
fn width(face:&Face<'_>,id:GlyphId)->Result<i64,String>{
    let advance=face.glyph_hor_advance(id).ok_or_else(||err("フォント幅情報がありません"))?;
    Ok(scaled(face,f64::from(advance)).round() as i64)
}
struct Layout{size:f64,x:f64,y:f64}
fn layout(face:&Face<'_>,field:&Field,text:&str)->Result<Layout,String>{
    let mut cursor=0.;let mut lo=0f64;let mut hi=0f64;
    let mut top=scaled(face,f64::from(face.ascender())).max(0.);
    let mut bottom=scaled(face,f64::from(face.descender())).min(0.);
    for c in text.chars(){
        let id=glyph(face,c)?;
        if let Some(b)=face.glyph_bounding_box(id){
            lo=lo.min(cursor+scaled(face,f64::from(b.x_min)));
            hi=hi.max(cursor+scaled(face,f64::from(b.x_max)));
            top=top.max(scaled(face,f64::from(b.y_max)));
            bottom=bottom.min(scaled(face,f64::from(b.y_min)));
        }
        cursor+=width(face,id)? as f64;
    }
    hi=hi.max(cursor);
    let (w,h)=if field.rotation%180==0{(field.width,field.height)}else{(field.height,field.width)};
    let text_w=(hi-lo)/1000.;
    let text_h=(top-bottom)/1000.;
    if text_h<=0. {return Err(err("フォントの高さが無効です"))}
    let size=field.size.min(if text_w>0.{w/text_w}else{field.size}).min(h/text_h);
    // Round down to 0.001pt to avoid width overflow when writing operators.
    let size=(size*1000.).floor()/1000.;
    if size+0.0001<field.min_size{return Err(err("文字が収まりません。マッピングを調整してください"))}
    let horizontal=match field.align{Align::Left=>0.,Align::Center=>(w-text_w*size)/2.,Align::Right=>w-text_w*size};
    let vertical=match field.vertical{Vertical::Bottom=>0.,Vertical::Center=>(h-text_h*size)/2.,Vertical::Top=>h-text_h*size};
    Ok(Layout{size,x:horizontal-lo*size/1000.,y:vertical-bottom*size/1000.})
}
fn embed(doc:&mut Document,font:&Font,chars:&BTreeMap<char,u16>,label:&str)->Result<ObjectId,String>{
    let face=font.face()?;
    let mut remap=GlyphRemapper::new();
    let mut glyphs=Vec::new();
    for (&c,&cid) in chars{let id=glyph(&face,c)?;glyphs.push((c,cid,remap.remap(id.0),width(&face,id)?));}
    let subset=subset(&font.data,font.index,&remap).map_err(|e|err(format!("フォントのサブセット化に失敗: {e:?}")))?;
    let font_name=format!("FPNATV+{label}");
    let file=stream(doc,dictionary!{"Length1"=>subset.len() as i64},subset)?;
    let bbox=face.global_bounding_box();
    let descriptor=doc.add_object(dictionary!{"Type"=>"FontDescriptor","FontName"=>Object::Name(font_name.as_bytes().to_vec()),
        "Flags"=>4,"FontBBox"=>vec![Object::Real(scaled(&face,f64::from(bbox.x_min))),Object::Real(scaled(&face,f64::from(bbox.y_min))),
            Object::Real(scaled(&face,f64::from(bbox.x_max))),Object::Real(scaled(&face,f64::from(bbox.y_max)))],
        "ItalicAngle"=>Object::Real(f64::from(face.italic_angle())),
        "Ascent"=>Object::Real(scaled(&face,f64::from(face.ascender()))),"Descent"=>Object::Real(scaled(&face,f64::from(face.descender()))),
        "CapHeight"=>Object::Real(scaled(&face,f64::from(face.capital_height().unwrap_or(face.ascender())))),
        "StemV"=>80,"FontFile2"=>file});
    glyphs.sort_by_key(|x|x.1);
    let mut gidmap=vec![0u8;(glyphs.len()+1)*2];
    let mut widths=Vec::new();
    let mut unicode=String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /FPNativeUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    for chunk in glyphs.chunks(100){
        writeln!(&mut unicode,"{} beginbfchar",chunk.len()).unwrap();
        for &(c,cid,gid,w) in chunk{
            let i=usize::from(cid)*2;
            gidmap[i..i+2].copy_from_slice(&gid.to_be_bytes());
            widths.push(Object::Integer(w));
            write!(&mut unicode,"<{cid:04X}> <").unwrap();
            let mut buf=[0u16;2];
            for u in c.encode_utf16(&mut buf){write!(&mut unicode,"{u:04X}").unwrap()}
            unicode.push_str(">\n");
        }
        unicode.push_str("endbfchar\n");
    }
    unicode.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend end\n");
    let ids=stream(doc,Dictionary::new(),gidmap)?;
    let to_unicode=stream(doc,Dictionary::new(),unicode.into_bytes())?;
    let name=Object::Name(font_name.as_bytes().to_vec());
    let cid_font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>name.clone(),
        "CIDSystemInfo"=>dictionary!{"Registry"=>Object::string_literal("Adobe"),"Ordering"=>Object::string_literal("Identity"),"Supplement"=>0},
        "FontDescriptor"=>descriptor,"CIDToGIDMap"=>ids,"DW"=>1000,"W"=>vec![Object::Integer(1),Object::Array(widths)]});
    Ok(doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type0","BaseFont"=>name,"Encoding"=>"Identity-H",
        "DescendantFonts"=>vec![Object::Reference(cid_font)],"ToUnicode"=>to_unicode}))
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::native_pdf_layout::{NAMES,COLORS,QUANTITIES,NUMBERS};
    use serde_json::json;
    struct Temp(PathBuf);
    impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn fixture()->(Temp,PathBuf,PathBuf){
        let dir=Temp(std::env::temp_dir().join(format!("fp-native-pdf-{}",uuid::Uuid::new_v4())));
        fs::create_dir(&dir.0).unwrap();
        let pdf=dir.0.join("blank.pdf");let map=dir.0.join("map.json");
        let mut d=Document::with_version("1.7");
        let pgs=d.new_object_id();
        let vector=d.add_object(Stream::new(Dictionary::new(),b"0 G 15 15 565 810 re S\n".to_vec()));
        let page=d.add_object(dictionary!{"Type"=>"Page","Parent"=>pgs,"Contents"=>vector});
        d.objects.insert(pgs,Object::Dictionary(dictionary!{"Type"=>"Pages","Kids"=>vec![Object::Reference(page)],"Count"=>1,
            "Resources"=>Dictionary::new(),"MediaBox"=>vec![0.into(),0.into(),595.into(),842.into()]}));
        let root=d.add_object(dictionary!{"Type"=>"Catalog","Pages"=>pgs});
        d.trailer.set("Root",root);d.save(&pdf).unwrap();
        fs::write(dir.0.join("fixture.ttf"),include_bytes!("../../tests/fixtures/native-pdf-test.ttf")).unwrap();
        let mut fields=serde_json::Map::new();
        for slot in 0..8{
            for (row,key) in [NAMES[slot],COLORS[slot],QUANTITIES[slot],NUMBERS[slot]].iter().enumerate(){
                fields.insert(key.to_string(),json!({"x":20.+140.*(slot%4) as f64,"y":430.-400.*(slot/4) as f64+40.*row as f64,
                    "width":130,"height":28,"size":12,"min_size":4,"rotation":if slot==0&&row==3{90}else{0}}));
            }
        }
        let digest=format!("{:x}",Sha256::digest(fs::read(&pdf).unwrap()));
        fs::write(&map,serde_json::to_vec(&json!({"version":1,"template_sha256":digest,"regular":{"path":"fixture.ttf"},"fields":fields})).unwrap()).unwrap();
        (dir,pdf,map)
    }
    #[test] fn native_vector_a4_pages_unicode_and_unique_output(){
        let (dir,pdf,map)=fixture();
        let native=NativePdf::load_paths(&pdf,&map).unwrap();
        let mut job=Job::parse(include_str!("../../sample-job.json")).unwrap();
        job.cards[0].name="日本語・ひらがな・カタカナ".into();
        for count in [1,80,400]{
            job.cards=vec![job.cards[0].clone();count];
            job.cards.last_mut().unwrap().is_final=true;
            let out=dir.0.join(format!("test-{count}.pdf"));
            let t=std::time::Instant::now();
            native.preflight(&job,800).unwrap();
            native.export(&job.part(0,800,0),&job.label_numbers_for_part(0,800,0),&out).unwrap();
            let elapsed=t.elapsed();let bytes=fs::metadata(&out).unwrap().len();
            let doc=Document::load(&out).unwrap();
            assert_eq!(doc.get_pages().len(),count.div_ceil(8));
            let page=*doc.get_pages().values().next().unwrap();
            let box_=doc.get_dictionary(page).unwrap().get(b"MediaBox").unwrap();
            assert_eq!(box_values(box_).unwrap(),[0.,0.,595.,842.]);
            // The same background Form object is shared, not rasterized.
            let forms:Vec<_>=doc.objects.values().filter_map(|o|o.as_stream().ok()).filter(|s|s.dict.get(b"Subtype").and_then(Object::as_name).ok()==Some(b"Form")).collect();
            assert_eq!(forms.len(),1);assert!(String::from_utf8_lossy(&forms[0].get_plain_content().unwrap()).contains("565 810 re S"));
            let text=doc.extract_text(&[1]).unwrap();
            assert!(text.contains("日本語"),"{text:?}");
            let last=doc.extract_text(&[count.div_ceil(8) as u32]).unwrap();
            assert!(last.contains("(完)"),"{last:?}");
            assert!(native.export(&job.part(0,800,0),&job.label_numbers_for_part(0,800,0),&out).is_err());
            println!("NATIVE_PDF_SYNTHETIC pages={} ms={} bytes={bytes}",count.div_ceil(8),elapsed.as_millis());
        }
    }
    // This probes an already-installed Windows font only. It never downloads,
    // installs, changes or redistributes a system font, and checks embedding
    // permissions via NativePdf::load_paths before exporting a temporary PDF.
    #[cfg(windows)]
    fn installed_japanese_fixture(pdf:&Path,map:&Path)->Option<(&'static str,u32,NativePdf)>{
        let root=std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(||PathBuf::from(r"C:\Windows")).join("Fonts");
        let mut mapping:serde_json::Value=serde_json::from_slice(&fs::read(&map).unwrap()).unwrap();
        let mut selected=None;
        for name in ["msgothic.ttc","meiryo.ttc","YuGothR.ttc","YuGothM.ttc","msmincho.ttc","ipaexg.ttf"]{
            let path=root.join(name);
            if !path.is_file(){continue}
            let data=match read_bounded(&path,MAX_FONT){Ok(v)=>v,Err(_)=>continue};
            let n=ttf_parser::fonts_in_collection(&data).unwrap_or(1).min(8);
            for index in 0..n{
                let face=match Face::parse(&data,index){Ok(v)=>v,Err(_)=>continue};
                if "日本語・ひらがな・カタカナ部材白完()1234567890".chars().any(|c|face.glyph_index(c).is_none()){continue}
                mapping["regular"]=json!({"path":path.to_string_lossy(),"index":index});
                fs::write(&map,serde_json::to_vec(&mapping).unwrap()).unwrap();
                if let Ok(native)=NativePdf::load_paths(&pdf,&map){
                    selected=Some((name,index,native));break
                }
            }
            if selected.is_some(){break}
        }
        selected
    }
    #[cfg(windows)]
    #[test] fn native_pdf_with_installed_japanese_font_if_available(){
        let (dir,pdf,map)=fixture();
        let Some((name,index,native))=installed_japanese_fixture(&pdf,&map) else {println!("NATIVE_PDF_WINDOWS_JAPANESE_FONT NOT_MEASURED: no supported embeddable installed font");return};
        let mut j=Job::parse(include_str!("../../sample-job.json")).unwrap();
        j.cards[0].name="日本語・ひらがな・カタカナ".into();j.cards[0].is_final=true;
        let out=dir.0.join("japanese.pdf");
        let t=std::time::Instant::now();
        native.preflight(&j,8).unwrap();
        native.export(&j.part(0,8,0),&j.label_numbers_for_part(0,8,0),&out).unwrap();
        let d=Document::load(&out).unwrap();
        let extracted=d.extract_text(&[1]).unwrap();
        assert!(extracted.contains("日本語"),"{extracted:?}");
        assert!(extracted.contains("(完)"),"{extracted:?}");
        println!("NATIVE_PDF_WINDOWS_JAPANESE_FONT PASS font={name} index={index} ms={} bytes={}",t.elapsed().as_millis(),fs::metadata(&out).unwrap().len());
    }
    #[cfg(windows)]
    #[derive(Clone,Copy,Default)]
    struct Metrics {cpu_100ns:u64,working_set:usize,peak_working_set:usize,read_ops:u64,write_ops:u64,read_bytes:u64,write_bytes:u64}
    #[cfg(windows)]
    fn process_metrics()->Metrics{
        use std::{ffi::c_void,mem::size_of};
        #[repr(C)]
        #[derive(Default)]
        struct FileTime{low:u32,high:u32}
        #[repr(C)]
        #[derive(Default)]
        struct IoCounters{read_ops:u64,write_ops:u64,other_ops:u64,read_bytes:u64,write_bytes:u64,other_bytes:u64}
        #[repr(C)]
        #[derive(Default)]
        struct MemoryCounters {cb:u32,page_faults:u32,peak_ws:usize,ws:usize,
            quota_peak_paged_pool:usize,quota_paged_pool:usize,quota_peak_nonpaged_pool:usize,quota_nonpaged_pool:usize,
            pagefile_usage:usize,peak_pagefile_usage:usize,private_usage:usize}
        #[link(name="kernel32")]
        unsafe extern "system"{
            fn GetCurrentProcess()->*mut c_void;
            fn GetProcessTimes(h:*mut c_void,creation:*mut FileTime,exit:*mut FileTime,kernel:*mut FileTime,user:*mut FileTime)->i32;
            fn GetProcessIoCounters(h:*mut c_void,io:*mut IoCounters)->i32;
        }
        #[link(name="psapi")]
        unsafe extern "system"{fn GetProcessMemoryInfo(h:*mut c_void,counters:*mut MemoryCounters,cb:u32)->i32;}
        let (mut creation,mut exit,mut kernel,mut user)=(FileTime::default(),FileTime::default(),FileTime::default(),FileTime::default());
        let mut io=IoCounters::default();
        let mut memory=MemoryCounters{cb:size_of::<MemoryCounters>() as u32,..Default::default()};
        // SAFETY: current process pseudo-handle, and correctly sized writable C ABI structures.
        unsafe{
            let h=GetCurrentProcess();
            assert_ne!(GetProcessTimes(h,&mut creation,&mut exit,&mut kernel,&mut user),0);
            assert_ne!(GetProcessIoCounters(h,&mut io),0);
            assert_ne!(GetProcessMemoryInfo(h,&mut memory,size_of::<MemoryCounters>() as u32),0);
        }
        let ticks=|t:FileTime|(u64::from(t.high)<<32)|u64::from(t.low);
        Metrics{cpu_100ns:ticks(kernel)+ticks(user),working_set:memory.ws,peak_working_set:memory.peak_ws,
            read_ops:io.read_ops,write_ops:io.write_ops,read_bytes:io.read_bytes,write_bytes:io.write_bytes}
    }
    // Run in a separate local test process, no live agent, network, printer or
    // Office. Captures process-level I/O counters (not physical disk reads)
    // and working-set high-water mark (not installed Agent idle RAM).
    #[cfg(windows)]
    #[test]
    #[ignore = "isolated synthetic benchmark; CI runs explicitly"]
    fn native_pdf_benchmark_windows(){
        let (dir,pdf,map)=fixture();
        let Some((name,index,native))=installed_japanese_fixture(&pdf,&map) else{
            println!("NATIVE_PDF_WINDOWS_BENCH NOT_MEASURED: no supported embeddable Japanese font");return
        };
        drop(native);
        let mut j=Job::parse(include_str!("../../sample-job.json")).unwrap();
        j.cards[0].name="日本語・ひらがな・カタカナ・試験".into();
        let base_card=j.cards[0].clone();
        for n_pages in [1,10,50]{
            j.cards=vec![base_card.clone();n_pages*8];
            j.cards.last_mut().unwrap().is_final=true;
            let part=j.part(0,800,0);
            let numbers=j.label_numbers_for_part(0,800,0);
            let mut wall=Vec::new();let mut cpu=Vec::new();
            let mut bytes=0u64;let mut read_ops=0;let mut write_ops=0;let mut read_bytes=0;let mut write_bytes=0;
            let initial=process_metrics();let mut peak=initial.peak_working_set;
            for i in 0..20{
                let output=dir.0.join(format!("bench-{n_pages}-{i}.pdf"));
                let before=process_metrics();let start=std::time::Instant::now();
                let native=NativePdf::load_paths(&pdf,&map).unwrap();
                native.preflight(&j,800).unwrap();
                native.export(&part,&numbers,&output).unwrap();
                wall.push(start.elapsed().as_micros() as u64);
                let after=process_metrics();
                cpu.push(after.cpu_100ns.saturating_sub(before.cpu_100ns)/10);
                read_ops+=after.read_ops.saturating_sub(before.read_ops);
                write_ops+=after.write_ops.saturating_sub(before.write_ops);
                read_bytes+=after.read_bytes.saturating_sub(before.read_bytes);
                write_bytes+=after.write_bytes.saturating_sub(before.write_bytes);
                peak=peak.max(after.peak_working_set);
                bytes+=fs::metadata(&output).unwrap().len();
                fs::remove_file(&output).unwrap();
            }
            wall.sort_unstable();cpu.sort_unstable();
            println!("NATIVE_PDF_WINDOWS_BENCH {}",json!({
                "pages":n_pages,"trials":20,"font":name,"index":index,
                "wall_ms":{"min":wall[0] as f64/1000.,"p50":(wall[9]+wall[10]) as f64/2000.,"p95":wall[18] as f64/1000.,"max":wall[19] as f64/1000.},
                "cpu_ms_p50":(cpu[9]+cpu[10]) as f64/2000.,
                "working_set_before_bytes":initial.working_set,"process_peak_working_set_bytes":peak,
                "read_ops_mean":read_ops as f64/20.,"write_ops_mean":write_ops as f64/20.,
                "read_bytes_mean":read_bytes as f64/20.,"write_bytes_mean":write_bytes as f64/20.,
                "pdf_bytes_mean":bytes as f64/20.,
                "scope":"Synthetic blank A4, 8/80/400 cards, loads real local font/template/map on every trial; no Office, no printer, no production"
            }));
        }
    }
    #[test] fn native_preflight_rejects_unknown_missing_glyph_and_wrong_sha(){
        let (_dir,pdf,map)=fixture();
        let e=NativePdf::load_paths(&pdf,&map).unwrap();
        let mut j=Job::parse(include_str!("../../sample-job.json")).unwrap();
        j.cells.insert("A1".into(),Some("test".into()));assert!(e.preflight(&j,8).is_err());
        j.cells.clear();j.cards[0].name="☃".into();assert!(e.preflight(&j,8).is_err());
        fs::write(&pdf,b"not pdf").unwrap();assert!(NativePdf::load_paths(&pdf,&map).is_err());
    }
    #[test] fn actual_native_agent_entry_saves_chunks_without_excel_or_printer(){
        let (dir,pdf,map)=fixture();
        let output=dir.0.join("output");let mut c=Config::default();
        c.pdf_engine="native".into();c.pdf_template_path=pdf.to_string_lossy().into_owned();c.pdf_mapping_path=map.to_string_lossy().into_owned();
        c.template_path="missing-excel-template.xlsx".into();c.pdf_printer_exe="no-real-printer.exe".into();
        c.print_mode="pdf".into();c.pdf_output_path=output.to_string_lossy().into_owned();c.max_pdf_pages=1;
        let mut j=Job::parse(include_str!("../../sample-job.json")).unwrap();j.cards=vec![j.cards[0].clone();9];j.copies=2;j.cards[8].is_final=true;
        super::super::engine::pdf_output(&c,&j).unwrap();
        let files:Vec<_>=fs::read_dir(&output).unwrap().map(|e|e.unwrap().path()).collect();
        assert_eq!(files.len(),4);
        let mut markers=0;
        for p in files{
            let d=Document::load(p).unwrap();assert_eq!(d.get_pages().len(),1);
            markers+=d.extract_text(&[1]).unwrap().matches("(完)").count();
        }
        assert_eq!(markers,1);
    }
}
