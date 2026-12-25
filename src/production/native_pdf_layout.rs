// PDF field model. Physical positions are never inferred from Excel addresses.
// The same Job planner (including final marker) is used by both exporters.
use super::Job;
use serde::Deserialize;
use std::collections::BTreeMap;

pub const NAMES: [&str; 8] = ["B8","H8","N8","T8","B32","H32","N32","T32"];
pub const COLORS: [&str; 8] = ["B12","H12","N12","T12","B36","H36","N36","T36"];
pub const QUANTITIES: [&str; 8] = ["B16","H16","N16","T16","B40","H40","N40","T40"];
pub const NUMBERS: [&str; 8] = ["E20","K20","Q20","W20","E44","K44","Q44","W44"];

#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontSpec {
    // Path relative to the mapping, or an absolute local path. TTC face index.
    pub path: String,
    #[serde(default)]
    pub index: u32,
}
#[derive(Debug,Clone,Copy,Deserialize,Default)]
#[serde(rename_all="lowercase")]
pub enum Align { Left, #[default] Center, Right }
#[derive(Debug,Clone,Copy,Deserialize,Default)]
#[serde(rename_all="lowercase")]
pub enum Vertical { Bottom, #[default] Center, Top }

#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub x:f64,pub y:f64,pub width:f64,pub height:f64,
    pub size:f64,pub min_size:f64,
    #[serde(default)] pub align:Align,
    #[serde(default)] pub vertical:Vertical,
    #[serde(default)] pub bold:bool,
    #[serde(default)] pub rotation:u16,
}
#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub version:u32,
    pub template_sha256:String,
    pub regular:FontSpec,
    pub bold:Option<FontSpec>,
    pub fields:BTreeMap<String,Field>,
}
impl Mapping {
    pub fn validate(&self,page_width:f64,page_height:f64)->Result<(),String>{
        if self.version!=1 || self.template_sha256.len()!=64 ||
            !self.template_sha256.bytes().all(|c|c.is_ascii_hexdigit()) {
            return Err("PDFマッピング: version / SHA-256 が無効です。".into());
        }
        if self.regular.path.trim().is_empty() || self.bold.as_ref().is_some_and(|f|f.path.trim().is_empty()) ||
            self.fields.len()>132 {
            return Err("PDFマッピング: フォントまたはセル数が無効です。".into());
        }
        for &key in NAMES.iter().chain(COLORS.iter()).chain(QUANTITIES.iter()).chain(NUMBERS.iter()) {
            if !self.fields.contains_key(key) {return Err(format!("PDFマッピング: 必須セル {key} がありません。"))}
        }
        for (key,f) in &self.fields {
            if canonical_cell(key).as_deref()!=Ok(key.as_str()) ||
                ![f.x,f.y,f.width,f.height,f.size,f.min_size,page_width,page_height].iter().all(|v|v.is_finite()) ||
                f.x<0.0 || f.y<0.0 || f.width<=0.0 || f.height<=0.0 ||
                f.x+f.width>page_width+0.01 || f.y+f.height>page_height+0.01 ||
                f.min_size<1.0 || f.size<f.min_size || f.size>144.0 ||
                !matches!(f.rotation,0|90|180|270) || (f.bold&&self.bold.is_none()) {
                return Err(format!("PDFマッピング: セル {key} の位置・フォントが無効です。"));
            }
        }
        Ok(())
    }
}

// Matches the production script: optional 原紙 qualifier, absolute or
// relative uppercase A1 address, max seven digits and no other sheet.
pub fn canonical_cell(raw:&str)->Result<String,String>{
    let address=if let Some((sheet,address))=raw.split_once('!'){
        if sheet.trim_matches(|c|c=='\''||c==' ')!="原紙" && !sheet.is_empty(){
            return Err("PDFマッピング: 原紙以外のシートは指定できません。".into())
        }
        address
    }else{raw};
    let a=address.strip_prefix('$').unwrap_or(address);
    let col=a.bytes().take_while(|b|b.is_ascii_uppercase()).count();
    if !(1..=3).contains(&col){return Err("PDFマッピング: セル番地が無効です。".into())}
    let row=a[col..].strip_prefix('$').unwrap_or(&a[col..]);
    if row.is_empty()||row.len()>7||row.starts_with('0')||!row.bytes().all(|b|b.is_ascii_digit()){
        return Err("PDFマッピング: セル番地が無効です。".into())
    }
    Ok(format!("{}{}",&a[..col],row))
}

/// The Excel exporter first writes all four fields for each of eight slots,
/// including empty slots, then applies cells to every page. Preserve that
/// ordering. Missing required fields/unknown override must fail closed.
pub fn page_fields(part:&Job,numbers:&[usize],mapping:&Mapping)->Result<Vec<BTreeMap<String,String>>,String>{
    if numbers.len()!=part.cards.len() || numbers.iter().any(|&n|n==0) {
        return Err("PDFマッピング: 番号データが無効です。".into())
    }
    let mut overrides=BTreeMap::new();
    for (key,value) in &part.cells{
        let address=canonical_cell(key)?;
        if !mapping.fields.contains_key(&address){
            return Err(format!("PDFマッピング: セル {address} が定義されていません。"))
        }
        // BTreeMap order intentionally matches the serialized Excel payload.
        overrides.insert(address,value.clone().unwrap_or_default());
    }
    let mut pages=Vec::new();
    for page in 0..part.cards.len().div_ceil(8).max(1){
        let mut fields=BTreeMap::new();
        for slot in 0..8{
            let i=page*8+slot;
            let card=part.cards.get(i);
            fields.insert(NAMES[slot].to_string(),card.map_or_else(String::new,|x|x.name.clone()));
            fields.insert(COLORS[slot].to_string(),card.map_or_else(String::new,|x|x.color.clone()));
            fields.insert(QUANTITIES[slot].to_string(),card.map_or_else(String::new,|x|x.quantity.clone()));
            fields.insert(NUMBERS[slot].to_string(),card.map_or_else(String::new,|x|format!("{}{}",numbers[i],if x.is_final{"(完)"}else{""})));
        }
        fields.extend(overrides.clone());
        pages.push(fields);
    }
    Ok(pages)
}

#[cfg(test)]
mod tests{
    use super::*;
    pub(crate) fn fixture()->Mapping{
        let f=Field{x:1.,y:1.,width:100.,height:30.,size:12.,min_size:6.,align:Align::Center,vertical:Vertical::Center,bold:false,rotation:0};
        Mapping{version:1,template_sha256:"0".repeat(64),regular:FontSpec{path:"test.ttf".into(),index:0},bold:None,
            fields:NAMES.iter().chain(COLORS.iter()).chain(QUANTITIES.iter()).chain(NUMBERS.iter()).map(|k|(k.to_string(),f.clone())).collect()}
    }
    #[test] fn cells_parity_and_invalid_mapping(){
        let mut m=fixture();
        assert!(m.validate(595.,842.).is_ok());
        for (raw,expected) in [("'原紙'!$B$8","B8"),("$H12","H12"),("ZZZ9999999","ZZZ9999999")] {
            assert_eq!(canonical_cell(raw).unwrap(),expected)
        }
        for raw in ["別紙!B8","B0","b8","B8x","ABCD1","B12345678","B8!H8"] {
            assert!(canonical_cell(raw).is_err(),"{raw}")
        }
        m.fields.get_mut("B8").unwrap().x=600.;
        assert!(m.validate(595.,842.).is_err());
    }
    #[test] fn final_marker_and_overrides_parity(){
        let mut j=Job::parse(include_str!("../../sample-job.json")).unwrap();
        j.cards=vec![j.cards[0].clone();50];
        j.cards[49].is_final=true;
        j.cells.insert("'原紙'!$B$8".into(),Some("日本語".into()));
        let mapping=fixture();
        let mut markers=Vec::new();
        for offset in (0..j.cards.len()).step_by(24){
            let part=j.part(offset,24,0);
            let pages=page_fields(&part,&j.label_numbers_for_part(offset,24,0),&mapping).unwrap();
            for p in pages{
                assert_eq!(p["B8"],"日本語");
                markers.extend(NUMBERS.iter().filter_map(|n|p[*n].ends_with("(完)").then(||p[*n].clone())));
            }
        }
        assert_eq!(markers,vec!["50(完)".to_string()]);
        j.cells.insert("A1".into(),Some("unknown".into()));
        assert!(page_fields(&j.part(0,24,0),&j.label_numbers_for_part(0,24,0),&mapping).is_err());
    }
}
