//! Pure game rules. Slots are row-major and contain canonical item names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack { pub id: String, pub count: u32 }
impl Stack {
    pub fn new(id: &str, count: u32) -> Self { Self { id: id.into(), count } }
}
pub type Grid = Vec<Option<Stack>>;
include!("patterns.rs");

fn matches_id(actual: &str, expected: &str) -> bool {
    actual == expected || (expected == "minecraft:logWood" &&
       actual.starts_with("minecraft:") && (actual.ends_with("_log") || actual.ends_with("_wood")))
}
pub fn shaped(grid: &[Option<Stack>]) -> Option<&'static str> {
    if grid.len() != 81 { return None; }
    let occupied: Vec<_> = grid.iter().enumerate().filter(|(_,s)| s.is_some()).map(|(i,_)| (i%9,i/9)).collect();
    let left = occupied.iter().map(|p|p.0).min()?;
    let top = occupied.iter().map(|p|p.1).min()?;
    for &(output, rows) in PATTERNS {
        let h=rows.len(); let w=rows[0].len();
        if left+w>9 || top+h>9 {continue}
        for mirror in [false,true] {
            let mut expected=0; let mut valid=true;
            for (y,row) in rows.iter().enumerate() {
                for x in 0..w {
                    let id=row[if mirror {w-1-x} else {x}];
                    if id.is_empty() {continue}
                    expected+=1;
                    match &grid[(top+y)*9+left+x] {
                        Some(s) if s.count>0 && matches_id(&s.id,id) => (),
                        _ => valid=false
                    }
                }
            }
            if valid && expected==occupied.len() {return Some(output)}
        }
    }
    None
}
pub fn output_at(index:usize) -> Option<&'static str> {
    const EXTRA: &[&str]=&["avaritia:infinity_catalyst","avaritia:ultimate_stew","avaritia:cosmic_meatballs"];
    if index<PATTERNS.len() {Some(PATTERNS[index].0)} else {EXTRA.get(index-PATTERNS.len()).copied()}
}
pub fn output_index(name:&str) -> Option<usize> {
    (0..PATTERNS.len()+3).find(|&i|output_at(i)==Some(name))
}
pub fn consume(grid: &mut Grid) {
    for slot in grid { if let Some(s)=slot { if s.count<=1 { *slot=None; } else {s.count-=1;} } }
}
pub fn shapeless(grid: &[Option<Stack>]) -> Option<&'static str> {
    let mut items: Vec<&str>=grid.iter().filter_map(|s|s.as_ref()).map(|s|s.id.as_str()).collect();
    const CATALYST: &[&str]=&["minecraft:emerald_block","avaritia:diamond_lattice","avaritia:crystal_matrix_ingot","avaritia:neutron_pile","avaritia:neutron_nugget","avaritia:neutronium_ingot","avaritia:ultimate_stew","avaritia:cosmic_meatballs","avaritia:endest_pearl","avaritia:singularity_iron","avaritia:singularity_gold","avaritia:singularity_lapis","avaritia:singularity_redstone","avaritia:singularity_quartz","avaritia:record_fragment"];
    const STEW: &[&str]=&["avaritia:neutron_pile","minecraft:wheat","minecraft:carrot","minecraft:potato","minecraft:beetroot","minecraft:apple","minecraft:melon_slice","minecraft:pumpkin","minecraft:cactus","minecraft:red_mushroom","minecraft:brown_mushroom"];
    const MEAT: &[&str]=&["avaritia:neutron_pile","minecraft:beef","minecraft:beef","minecraft:chicken","minecraft:chicken","minecraft:porkchop","minecraft:porkchop","minecraft:rabbit","minecraft:rabbit","minecraft:cod","minecraft:cod"];
    items.sort_unstable();
    for (recipe,out) in [(CATALYST,"avaritia:infinity_catalyst"),(STEW,"avaritia:ultimate_stew"),(MEAT,"avaritia:cosmic_meatballs")] {
        let mut r=recipe.to_vec();r.sort_unstable();
        if items==r {return Some(out)}
    }
    None
}
pub fn threshold(id: &str) -> Option<(u32, &'static str)> {
    let value=match id {
      "minecraft:iron_block" => (400,"avaritia:singularity_iron"),
      "minecraft:gold_block" => (200,"avaritia:singularity_gold"),
      "minecraft:lapis_block" => (400,"avaritia:singularity_lapis"),
      "minecraft:redstone_block" => (500,"avaritia:singularity_redstone"),
      "minecraft:diamond_block" => (300,"avaritia:singularity_diamond"),
      "minecraft:emerald_block" => (200,"avaritia:singularity_emerald"),
      "minecraft:quartz_block" => (200,"avaritia:singularity_quartz"),
      s if s.starts_with("minecraft:music_disc_") => (1,"avaritia:record_fragment"),
      _ => return None
    }; Some(value)
}
#[derive(Default, Debug, Clone)]
pub struct Compressor { pub kind: String, pub amount: u32 }
impl Compressor {
    /// Returns consumed input and produced output. Progress survives changes of input stack.
    pub fn step(&mut self, id: &str, available: u32, room: u32) -> (u32,u32) {
        let Some((cost,_))=threshold(id) else {return (0,0)};
        if room==0 {return (0,0)}
        if !self.kind.is_empty() && self.kind!=id && self.amount>0 {return (0,0)}
        let take=available.min(cost.saturating_mul(room).saturating_sub(self.amount));
        if take==0 {return (0,0)}
        self.kind=id.into(); self.amount+=take;
        let produced=self.amount/cost;self.amount%=cost;
        if self.amount==0 {self.kind.clear()}
        (take,produced)
    }
}
pub fn collector(progress: u32, ticks: u32, room: u32) -> (u32,u32) {
    if room==0 {return (progress,0)}
    let total=progress as u64+ticks as u64;
    let made=(total/7111).min(room as u64) as u32;
    ((total-made as u64*7111).min(7110) as u32,made)
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn compressor_preserves_progress() {
  let mut c=Compressor::default();
  assert_eq!(c.step("minecraft:iron_block",64,1),(64,0));
  assert_eq!(c.step("minecraft:gold_block",64,1),(0,0));
  for _ in 0..5 {c.step("minecraft:iron_block",64,1);}
  assert_eq!(c.step("minecraft:iron_block",64,1),(16,1));
  assert_eq!(c.amount,0);
 }
 #[test] fn collector_capacity() {assert_eq!(collector(7110,1,1),(0,1));assert_eq!(collector(7000,50,0),(7000,0));}
 #[test] fn shifted_and_mirrored_patterns() {
  for &(output, rows) in PATTERNS {
   let width=rows[0].len(); let height=rows.len();
   for mirror in [false,true] {
    let (left,top)=(9-width,9-height);
    let mut grid=vec![None;81];
    for (y,row) in rows.iter().enumerate() {
     for x in 0..width {
      let id=row[if mirror {width-1-x} else {x}];
      if !id.is_empty() {
       grid[(top+y)*9+left+x]=Some(Stack::new(if id=="minecraft:logWood" {"minecraft:oak_log"} else {id},1));
      }
     }
    }
    assert_eq!(shaped(&grid),Some(output));
   }
  }
 }
 #[test] fn shapeless_rejects_extra_and_accepts_duplicates() {
  let mut grid=vec![None;81];
  for (i,id) in ["avaritia:neutron_pile","minecraft:beef","minecraft:beef",
   "minecraft:chicken","minecraft:chicken","minecraft:porkchop","minecraft:porkchop",
   "minecraft:rabbit","minecraft:rabbit","minecraft:cod","minecraft:cod"].iter().enumerate() {
   grid[i]=Some(Stack::new(id,1));
  }
  assert_eq!(shapeless(&grid),Some("avaritia:cosmic_meatballs"));
  grid[80]=Some(Stack::new("minecraft:dirt",1));
  assert_eq!(shapeless(&grid),None);
 }
 #[test] fn all_patterns() {
  for &(id,rows) in PATTERNS {
   let mut g=vec![None;81];
   for (y,row) in rows.iter().enumerate() {for (x,id) in row.iter().enumerate() {
    if !id.is_empty() {g[y*9+x]=Some(Stack::new(if *id=="minecraft:logWood" {"minecraft:oak_log"} else {id},1));}
   }}
   assert_eq!(shaped(&g),Some(id));
   let i=g.iter().position(Option::is_some).unwrap();g[i]=None;
   assert_eq!(shaped(&g),None);
  }
 }
}
