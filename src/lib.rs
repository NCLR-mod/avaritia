pub mod rules;
mod visuals;
use mod_api::{Hooks, Registrar, RegistrationContext, BlockEntityPart, BlockPart, Host,
    ServerHost, ClientHost, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent,
    Screen, ScreenEvent, ScreenDrawEvent, UseWithoutItemEvent, InteractionResult,
    ItemStack, Identifier, ModContainer, Tag, LevelDimension, RegisterRuntimeSpritesEvent, RegistrationContext as RegContext, RuntimeSprite, TextureAtlas, ItemPart, DamageItemEvent, Flow, EquipmentSlot, PlayerTickPostEvent, HostSide, ActiveEffect, LivingEntityUseItemFinishEvent};
use rules::{Stack, Grid};

const MACHINES: [&str;5] = ["dire_craft","neutron_collector","neutronium_compressor","double_craft","triple_craft"];
static ACTIVE_VOIDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[derive(Default)]
pub struct Avaritia {
    sword: std::sync::OnceLock<mod_api::ItemKey>,
    portal: std::sync::OnceLock<mod_api::ParticleKey>,
    full_sets: std::sync::Mutex<std::collections::HashSet<u32>>,
    mining: std::sync::Mutex<std::collections::HashSet<u32>>,
    chest_sets: std::sync::Mutex<std::collections::HashSet<u32>>,
    sword_blocks: std::sync::Mutex<std::collections::HashSet<u32>>,
    book: std::sync::OnceLock<mod_api::RecipeBookTypeKey>,
    double_book: std::sync::OnceLock<mod_api::RecipeBookTypeKey>,
    triple_book: std::sync::OnceLock<mod_api::RecipeBookTypeKey>,
    recipe_granted: std::sync::Mutex<std::collections::HashSet<u128>>,
}
static FLIGHT: mod_api::AttachmentType<i32> = mod_api::AttachmentType {
    namespace:"avaritia", name:"granted_flight", default:||0,
    codec:Some(mod_api::AttachmentCodec {
        encode:|n| Ok([("value".into(),Tag::Int(*n))].into()),
        decode:|data| match data.get(&"value".into()) {
            Some(Tag::Int(n))=>Ok(*n), _=>Err(mod_api::AttachmentError::Decode)
        },
    }),
    copy_on_death:false, sync:false,
};
// Saved with the void entity so a world reload does not restart its lifetime.
static VOID_AGE: mod_api::AttachmentType<i32> = mod_api::AttachmentType {
    namespace:"avaritia", name:"void_age", default:||0,
    codec:Some(mod_api::AttachmentCodec {
        encode:|n| Ok([("value".into(),Tag::Int(*n))].into()),
        decode:|data| match data.get(&"value".into()) {
            Some(Tag::Int(n))=>Ok(*n), _=>Err(mod_api::AttachmentError::Decode)
        },
    }),
    copy_on_death:false, sync:false,
};
// Resume bounded block work across ticks, including after a world reload.
static VOID_CURSOR: mod_api::AttachmentType<i32> = mod_api::AttachmentType {
    namespace:"avaritia", name:"void_cursor", default:||0,
    codec:Some(mod_api::AttachmentCodec {
        encode:|n| Ok([("value".into(),Tag::Int(*n))].into()),
        decode:|data| match data.get(&"value".into()) {
            Some(Tag::Int(n))=>Ok(*n), _=>Err(mod_api::AttachmentError::Decode)
        },
    }),
    copy_on_death:false, sync:false,
};
fn void_offsets() -> &'static Vec<[i32;3]> {
    static OFFSETS:std::sync::OnceLock<Vec<[i32;3]>>=std::sync::OnceLock::new();
    OFFSETS.get_or_init(|| {
        let mut offsets=Vec::new();
        for y in -5..=5 {for z in -5..=5 {for x in -5..=5 {
            if x*x+y*y+z*z<=25 {offsets.push([x,y,z]);}
        }}}
        offsets.sort_by_key(|p|p.iter().map(|v|v*v).sum::<i32>());
        offsets
    })
}
fn void_nbt() -> mod_api::Compound {
    ["NoAI","NoGravity","Silent","Invulnerable","PersistenceRequired","Invisible"]
        .into_iter().map(|k|(k.into(),Tag::Byte(1))).collect()
}
fn void_scale(age:i32) -> f64 {
    let life=(age as f64/186.).clamp(0.,1.);
    let t=if life<0.95 {0.005+((1.-(life/0.95-1.).powi(2)).max(0.)).sqrt()*0.995}
          else { (1.-((1.-life)/0.05-1.).powi(2)).max(0.).sqrt() };
    10.*t
}
fn arrow_nbt(motion:[f64;3], owner:Option<u128>) -> mod_api::Compound {
    let mut n:mod_api::Compound=[("Motion".into(),Tag::List(motion.into_iter().map(|v|Tag::Double(v.to_bits())).collect())),
        ("damage".into(),Tag::Double(20f64.to_bits())),("pickup".into(),Tag::Byte(2))].into();
    if let Some(id)=owner {
        n.insert("Owner".into(),Tag::IntArray((0..4).rev().map(|i|(id>>(i*32)) as i32).collect()));
    }
    n
}
struct Machine(usize);
struct Activate;
#[mod_api::horizon_part]
impl BlockPart for Machine {}
#[mod_api::horizon_part]
impl BlockPart for Activate {
    fn use_without_item(&self, host: &mut dyn ServerHost, e: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let dimension=match &e.click.dimension {
            LevelDimension::Overworld => "minecraft:overworld".to_owned(),
            LevelDimension::Nether => "minecraft:the_nether".to_owned(),
            LevelDimension::End => "minecraft:the_end".to_owned(),
            LevelDimension::Custom(k) => k.to_string(),
        };
        let level=host.level(&dimension)?;
        let entity=host.block_entity(level,e.click.pos)?;
        let player=host.player(e.click.player)?;
        if player.open_menu(host,entity).unwrap_or(false) {Some(InteractionResult::Consume)} else {None}
    }
    fn use_item_on(&self, host: &mut dyn ServerHost, e: &mut mod_api::UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let _=(host,e); Some(InteractionResult::TryWithEmptyHand)
    }
}

fn id(host: &dyn Host, stack: &ItemStack) -> String { stack.item().id(host) }
fn make(host: &dyn Host, name: &str, count:u32) -> Option<ItemStack> {
    let key=host.item_key(&Identifier::parse(name).ok()?)?;
    let mut stack=ItemStack::new(key,count)?;
    if name=="avaritia:infinity_pickaxe" {apply_pick_efficiency(&mut stack);}
    Some(stack)
}
fn apply_pick_efficiency(stack:&mut ItemStack) {
    let mut levels=match stack.components().and_then(|c|c.as_nbt().get(&"minecraft:enchantments".into())) {
        Some(Tag::Compound(c))=>c.clone(),_=>mod_api::Compound::default()
    };
    levels.insert("minecraft:efficiency".into(),Tag::Int(10));
    let patch=[("minecraft:enchantments".into(),Tag::Compound(levels))].into();
    let _=stack.apply_components(&patch);
}
fn grid(host: &dyn Host, items: &[Option<ItemStack>]) -> Grid {
    items.iter().map(|s|s.as_ref().map(|s|Stack::new(&id(host,s),s.count()))).collect()
}
fn number(nbt: &mod_api::Compound, key: &str) -> u32 {
    match nbt.get(&key.into()) {Some(Tag::Int(n)) => (*n).max(0) as u32,_=>0}
}
fn set_number(nbt:&mut mod_api::Compound,key:&str,n:u32) {
    nbt.insert(key.into(),Tag::Int(n as i32));
}
fn layout(kind:usize) -> (f32,f32, Vec<Option<mod_api::ScreenSlot>>,f32,f32) {
    let mut slots=Vec::new();
    let mut add=|x:f32,y:f32|slots.push(Some(mod_api::ScreenSlot { position:[x,y], no_item_icon:None }));
    match kind {
        0 => {for y in 0..9 {for x in 0..9 {add(12.+18.*x as f32,8.+18.*y as f32)}} slots.push(None);},
        1 => add(76.,31.),
        2 => {add(39.,35.);add(116.,34.);},
        _ => {for y in 0..3 {for x in 0..3 {add(30.+18.*x as f32,17.+18.*y as f32)}} add(124.,35.);}
    }
    if kind==0 {(238.,256.,slots,174.,38.)} else {(176.,166.,slots,84.,8.)}
}
fn tool_mode(stack:&ItemStack) -> bool {
    stack.components().and_then(|c|c.as_nbt().get(&"minecraft:custom_data".into()))
        .is_some_and(|t|matches!(t,Tag::Compound(c) if matches!(c.get(&"avaritia_mode".into()),Some(Tag::Int(1)))))
}
fn toggle_tool(side:HostSide,stack:&ItemStack,hand:mod_api::Hand,player:u128,entity_id:i32) -> Option<InteractionResult> {
    let host:&dyn Host=match &side {HostSide::Server(h)=>&**h,HostSide::Client(h)=>*h};
    if !matches!(id(host,stack).as_str(),"avaritia:infinity_pickaxe"|"avaritia:infinity_shovel") {return None}
    if !host.entity(entity_id as u32).and_then(|e|e.is_crouching(host)).unwrap_or(false) {return None}
    if let HostSide::Server(host)=side {
        let living=host.player(player).and_then(|p|host.living(p.entity()))?;
        let mut next=stack.clone();
        let mut data=match stack.components().and_then(|c|c.as_nbt().get(&"minecraft:custom_data".into())) {
            Some(Tag::Compound(c))=>c.clone(),_=>mod_api::Compound::default()
        };
        data.insert("avaritia_mode".into(),Tag::Int(if tool_mode(stack) {0} else {1}));
        let patch=[("minecraft:custom_data".into(),Tag::Compound(data))].into();
        if next.apply_components(&patch).is_err() {return Some(InteractionResult::Fail)}
        if id(&*host,stack)=="avaritia:infinity_pickaxe" {apply_pick_efficiency(&mut next);}
        if !living.set_hand_item(host,hand,Some(next)).unwrap_or(false) {return Some(InteractionResult::Fail)}
    }
    Some(InteractionResult::Consume)
}
static HARVEST: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<u128,Vec<ItemStack>>>> =
    std::sync::LazyLock::new(||std::sync::Mutex::new(std::collections::HashMap::new()));
fn pack_clusters(host:&dyn Host,drops:Vec<ItemStack>) -> Vec<ItemStack> {
    let mut result=Vec::new();
    let mut entries=Vec::new();
    let mut count=0u32;
    let finish=|entries:&mut Vec<Tag>,result:&mut Vec<ItemStack>| {
        if entries.is_empty() {return}
        if let Some(mut cluster)=make(host,"avaritia:matter_cluster",1) {
            let data=[("avaritia_items".into(),Tag::List(std::mem::take(entries)))].into();
            let patch=[("minecraft:custom_data".into(),Tag::Compound(data))].into();
            if cluster.apply_components(&patch).is_ok() {result.push(cluster);}
        }
    };
    for stack in drops {
        let mut left=stack.count();
        while left>0 {
            let n=left.min(4096-count);
            let mut part=stack.clone();
            if part.set_count(n).is_err() {break}
            if let Some(nbt)=part.to_nbt(host) {entries.push(Tag::Compound(nbt));count+=n;}
            else {break}
            left-=n;
            if count==4096 {finish(&mut entries,&mut result);count=0;}
        }
    }
    finish(&mut entries,&mut result);
    result
}
struct MatterCluster;
#[mod_api::horizon_part]
impl ItemPart for MatterCluster {
    fn tooltip(&self,host:&dyn ClientHost,e:&mut mod_api::TooltipEvent<'_>) {
        let entries=match e.stack.components().and_then(|c|c.as_nbt().get(&"minecraft:custom_data".into())) {
            Some(Tag::Compound(c))=>match c.get(&"avaritia_items".into()) {Some(Tag::List(items))=>items,_=>return},
            _=>return,
        };
        let stacks:Vec<_>=entries.iter().filter_map(|t|match t {
            Tag::Compound(data)=>ItemStack::from_nbt(host,data),_=>None
        }).collect();
        let count:u32=stacks.iter().map(|s|s.count()).sum();
        e.lines.push((mod_api::Text::literal(format!("{count}/4096")),0xffaaaaaa));
        if host.modifiers().shift() {
            for stack in stacks {
                let name=id(host,&stack).replace(':',".");
                let text=mod_api::Text::translate(format!("item.{name}"),vec![])
                    .append(mod_api::Text::literal(format!(" × {}",stack.count())));
                e.lines.push((text,u32::MAX));
            }
        } else {
            e.lines.push((mod_api::Text::literal("按住 Shift 查看内容"),0xff777777));
        }
    }
    fn use_item(&self,side:HostSide,e:&mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        let entries=match e.stack.components().and_then(|c|c.as_nbt().get(&"minecraft:custom_data".into())) {
            Some(Tag::Compound(c))=>match c.get(&"avaritia_items".into()) {Some(Tag::List(items))=>items.clone(),_=>return None},
            _=>return None,
        };
        if let HostSide::Server(host)=side {
            let player=host.player(e.player)?;
            let living=host.living(player.entity())?;
            let mut remaining=Vec::new();
            for entry in entries {
                let Tag::Compound(ref data)=entry else {continue};
                let Some(stack)=ItemStack::from_nbt(&*host,data) else {remaining.push(entry);continue};
                match player.drop_stack(host,stack,false) {
                    Ok(None)=>(), _=>remaining.push(entry),
                }
            }
            let next=if remaining.is_empty() {None} else {
                let mut stack=e.stack.clone();
                let data=[("avaritia_items".into(),Tag::List(remaining))].into();
                let patch=[("minecraft:custom_data".into(),Tag::Compound(data))].into();
                if stack.apply_components(&patch).is_err() {return Some(InteractionResult::Fail)}
                Some(stack)
            };
            if !living.set_hand_item(host,e.hand,next).unwrap_or(false) {return Some(InteractionResult::Fail)}
        }
        Some(InteractionResult::Consume)
    }
}
struct EndestPearl;
#[mod_api::horizon_part]
impl ItemPart for EndestPearl {
    fn use_item(&self,side:HostSide,e:&mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Server(host)=side {
            let player=host.player(e.player)?;
            let living=host.living(player.entity())?;
            let kind=Identifier::parse("avaritia:endest_pearl").ok()?;
            if host.spawn_projectile_from_rotation(living,&kind,e.stack,0.0,1.5,1.0).is_none() {
                return Some(InteractionResult::Fail)
            }
            if !player.abilities(&*host).is_some_and(|a|a.instabuild) {
                let next=if e.stack.count()<=1 {None} else {
                    let mut stack=e.stack.clone(); let _=stack.set_count(stack.count()-1); Some(stack)
                };
                let _=living.set_hand_item(host,e.hand,next);
            }
        }
        Some(InteractionResult::Consume)
    }
}
struct SkullSword;
#[mod_api::horizon_part]
impl ItemPart for SkullSword {
    fn hurt_enemy(&self,host:&mut dyn ServerHost,e:&mut mod_api::HurtEnemyEvent<'_>) {
        if let Some(entity)=host.entity(e.entity) {entity.set_remaining_fire_ticks(host,160);}
    }
}
fn fire_heaven_arrow(host:&mut dyn ServerHost, uuid:u128, _stack:&ItemStack, ticks:i32) {
    let f=(ticks.max(0) as f32/13.0).min(1.0);
    let power=((f*f+2.0*f)/3.0).min(1.0);
    if power<0.1 {return}
    let Some(player)=host.player(uuid) else{return};
    let entity=player.entity();
    let Some(eye)=entity.eye_position(&*host) else{return};
    let Some(view)=entity.view_vector(&*host) else{return};
    let Some(living)=host.living(entity) else{return};
    let _=living; // The projectile is owned by the player below.
    let Some(level)=player.level(&*host) else{return};
    let owner=entity.uuid(host);
    let mut nbt=arrow_nbt(view.map(|v|v*power as f64*3.0),owner);
    if power>=1.0 {nbt.insert("crit".into(),Tag::Byte(1));}
    let pos=[eye[0],eye[1]-0.1,eye[2]];
    let Some(dimension)=level.dimension().id(&*host) else{return};
    if let Some(n)=host.summon(&dimension, "minecraft:arrow",pos,nbt) {
        if let Some(arrow)=host.entity(n) {let _=arrow.add_tag(host,"avaritia_heaven");}
    }
}
struct InfinityGear;
#[mod_api::horizon_part]
impl ItemPart for InfinityGear {
    fn damage_item(&self, _: &mut dyn ServerHost, e: &mut DamageItemEvent<'_>) -> Flow {
        e.amount=0;
        e.break_now=false;
        Flow::Continue
    }

    fn use_duration(&self,host:&dyn Host,e:&mut mod_api::UseDurationEvent<'_>) {
        if id(host,e.stack)=="avaritia:infinity_bow" {e.duration=13;}
    }
    fn use_animation(&self,host:&dyn ClientHost,e:&mut mod_api::UseAnimationEvent<'_>) {
        if id(host,e.stack)=="avaritia:infinity_bow" {*e.animation=mod_api::UseAnimation::Bow;}
    }
    fn use_item(&self,side:HostSide,e:&mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        let host:&dyn Host=match &side {HostSide::Server(h)=>&**h,HostSide::Client(h)=>*h};
        if id(host,e.stack)=="avaritia:infinity_bow" {
            if let HostSide::Server(host)=side {
                let player=host.player(e.player)?;
                let living=host.living(player.entity())?;
                if !living.start_using_item(host,e.hand) {return Some(InteractionResult::Fail)}
            }
            return Some(InteractionResult::Consume)
        }
        if id(host,e.stack)=="avaritia:infinity_axe" {
            if !host.entity(e.player_entity_id as u32).and_then(|p|p.is_crouching(host)).unwrap_or(false) {return None}
            if let HostSide::Server(host)=side {
                let player=host.player(e.player)?;
                let level=player.level(&*host)?;
                let center=player.entity().position(&*host)?.map(|v|v.floor() as i32);
                let uuid=player.uuid();
                HARVEST.lock().unwrap().insert(uuid,Vec::new());
                for y in -3..=23 {for z in -13..=13 {for x in -13..=13 {
                    let pos=[center[0]+x,center[1]+y,center[2]+z];
                    if let Some(block)=level.block(&*host,pos) {
                        if host.block_in_tag(block,"minecraft:logs")==Some(true) && host.block_entity(level,pos).is_none() {
                            player.destroy_block(host,pos,false);
                        }
                    }
                }}}
                let drops=HARVEST.lock().unwrap().remove(&uuid).unwrap_or_default();
                for cluster in pack_clusters(&*host,drops) {
                    let _=level.pop_resource(host,center,cluster);
                }
            }
            return Some(InteractionResult::Consume)
        }
        toggle_tool(side,e.stack,e.hand,e.player,e.player_entity_id)
    }
    fn on_use_tick(&self,side:HostSide,e:&mut mod_api::OnUseTickEvent<'_>) {
        let HostSide::Server(host)=side else{return};
        if id(&*host,e.stack)!="avaritia:infinity_bow" || e.remaining!=1 {return}
        if let Some(player)=host.players().acting_player() {
            fire_heaven_arrow(host,player.uuid(),e.stack,13);
        }
    }
    fn release_using(&self,side:HostSide,e:&mut mod_api::ReleaseUsingEvent<'_>) {
        let HostSide::Server(host)=side else{return};
        if id(&*host,e.stack)!="avaritia:infinity_bow" {return}
        if let Some(player)=host.players().acting_player() {
            fire_heaven_arrow(host,player.uuid(),e.stack,13-e.time_left);
        }
    }
    fn use_on(&self,mut side:HostSide,e:&mut mod_api::UseOnEvent<'_>) -> Option<InteractionResult> {
        if let Some(result)=toggle_tool(side.reborrow(),e.stack,e.hand,e.player,e.player_entity_id) {return Some(result)}
        let host:&dyn Host=match &side {HostSide::Server(h)=>&**h,HostSide::Client(h)=>*h};
        if id(host,e.stack)!="avaritia:infinity_hoe" || e.face!=[0,1,0] {return None}
        let HostSide::Server(host)=side else{return Some(InteractionResult::Consume)};
        let player=host.player(e.player)?;
        let level=player.level(&*host)?;
        let center=level.block_transform(&*host,player,e.hand,e.stack,e.pos,e.hit)?;
        for dx in -4..=4 {for dz in -4..=4 {
            let pos=[e.pos[0]+dx,e.pos[1],e.pos[2]+dz];
            if player.may_use_item_at(&*host,pos,mod_api::BlockFace::Up,e.stack)!=Some(true) {continue}
            let hit=mod_api::BlockHit::new([pos[0] as f64+0.5,pos[1] as f64+1.,pos[2] as f64+0.5],[0,1,0],false);
            if let Some(change)=level.block_transform(&*host,player,e.hand,e.stack,pos,hit) {
                let _=level.set_block(host,pos,change.state,mod_api::BlockUpdateFlags::NEIGHBORS|mod_api::BlockUpdateFlags::CLIENTS);
            }
        }}
        // Harvest crops through the player's break path, collecting their drops.
        let uuid=player.uuid();
        if let Ok(mut active)=HARVEST.lock() { active.insert(uuid,Vec::new()); }
        for dx in -4..=4 {for dz in -4..=4 {
            let pos=[e.pos[0]+dx,e.pos[1]+1,e.pos[2]+dz];
            if let Some(block)=level.block(&*host,pos) {
                if host.block_in_tag(block,"minecraft:crops")==Some(true) {
                    player.destroy_block(host,pos,false);
                }
            }
        }}
        let drops=HARVEST.lock().unwrap().remove(&uuid).unwrap_or_default();
        for cluster in pack_clusters(&*host,drops) {
            let _=level.pop_resource(host,e.pos,cluster);
        }
        player.play_sound(host,&center.sound,mod_api::SoundSource::Players,0.3,1.);
        Some(InteractionResult::Consume)
    }
}
#[mod_api::horizon_part]
impl BlockEntityPart for Machine {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {e.ticks=self.0<3;}
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        let (width,height,slots,inventory_y,inventory_x)=layout(self.0);
        Some(Screen {width,height,slots,inventory_y,inventory_x,own_labels:true,own_background:self.0<3,..Default::default()})
    }
    fn screen_draw(&self, host: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        let [x,y]=e.origin;
        let title=match self.0 {0=>"终极工作台",1=>"中子态素收集器",2=>"中子态素压缩机",3=>"压缩工作台",_=>"二重压缩工作台"};
        if self.0<3 {
            let (sprite,w,h)=match self.0 {
                0=>("avaritia:gui/dire_crafting_gui",238.,256.),
                1=>("avaritia:gui/neutron_collector_gui",176.,166.),
                _=>("avaritia:gui/compressor",176.,166.),
            };
            e.draw.sprite(sprite,[0.,0.,w,h],[x,y,w,h],None);
        }
        e.draw.text(title,[x+8.,y+6.],0xff404040,false);
        if self.0==0 {
            if let Some(index)=e.data.get(1).copied().filter(|n|*n>0) {
                if let Some(name)=rules::output_at((index-1) as usize) {
                    if let Ok(ident)=Identifier::parse(name) {
                        if let Some(key)=host.item_key(&ident) {e.draw.item(key,[x+207.,y+78.],16.);}
                    }
                }
            }
        }
        if self.0==1 || self.0==2 {
            let n=e.data.first().copied().unwrap_or(0).max(0) as f32;
            let max=if self.0==1 {7111.} else {500.};
            e.draw.fill([x+70.,y+60.,x+106.,y+64.],0xff555555);
            e.draw.fill([x+70.,y+60.,x+70.+36.*(n/max).clamp(0.,1.),y+64.],0xff72cfff);
        }
    }
    fn screen_click(&self,_:&dyn ClientHost,e:&mut mod_api::ScreenClickEvent<'_>) -> Option<i32> {
        if self.0==0 && !e.right && e.at[0]>=206. && e.at[0]<226. && e.at[1]>=77. && e.at[1]<97. {Some(1)} else {None}
    }
    fn menu_button(&self,host:&mut dyn ServerHost,e:&mut mod_api::MenuButtonEvent<'_>) {
        if self.0!=0 || e.context.id!=1 {return}
        let slots=&e.entity.items;
        let g=grid(&*host,&slots[..slots.len().min(81)]);
        let Some(out)=rules::shaped(&g).or_else(||rules::shapeless(&g)) else{return};
        let result=match e.carried.as_ref() {
            None=>make(&*host,out,1),
            Some(s) if id(&*host,s)==out && s.count()<64 => {
                let mut next=s.clone(); if next.set_count(s.count()+1).is_err(){return} Some(next)
            },
            _=>return,
        };
        let Some(result)=result else{return};
        for slot in e.entity.items.iter_mut().take(81) {
            if let Some(s)=slot {
                if s.count()<=1 {*slot=None;} else {let _=s.set_count(s.count()-1);}
            }
        }
        *e.carried=Some(result);
    }
    fn block_entity_tick(&self, host:&mut dyn ServerHost, e:&mut BlockEntityTickEvent<'_>) {
        let h:&dyn Host=&*host;
        let ent=&mut e.entity;
        match self.0 {
            1 => {
                if ent.items.is_empty() {ent.items.resize(1,None);}
                let room=match ent.items[0].as_ref() {None=>64,Some(s) if id(h,s)=="avaritia:neutron_pile"=>64u32.saturating_sub(s.count()),_=>0};
                let progress=number(&ent.nbt,"progress");
                let (next,made)=rules::collector(progress,1,room);
                if next==progress && made==0 {*e.reply=BlockEntityTickReply::Unchanged;return}
                set_number(&mut ent.nbt,"progress",next);
                ent.data=vec![next as i32];
                if made>0 {
                    if let Some(s)=ent.items[0].as_mut() {let _=s.set_count(s.count()+made);}
                    else {ent.items[0]=make(h,"avaritia:neutron_pile",made);}
                }
            },
            2 => {
                if ent.items.len()<2 {ent.items.resize(2,None);}
                let Some(input)=ent.items[0].as_ref() else {*e.reply=BlockEntityTickReply::Unchanged;return};
                let input_count=input.count();
                let name=id(h,input);
                let Some((cost,out))=rules::threshold(&name) else {*e.reply=BlockEntityTickReply::Unchanged;return};
                let record=name.starts_with("minecraft:music_disc_");
                let produced=if record {8} else {1};
                let room=match ent.items[1].as_ref() {None=>64,Some(s) if id(h,s)==out=>64u32.saturating_sub(s.count()),_=>0};
                if room<produced {*e.reply=BlockEntityTickReply::Unchanged;return}
                let key=format!("progress_{}",name.replace(':',"_"));
                let progress=number(&ent.nbt,&key);
                let take=if record {1} else {input_count.min(1)};
                let total=progress+take;
                let made=if record || total>=cost {produced} else {0};
                let next=if record {0} else {total%cost};
                set_number(&mut ent.nbt,&key,next);ent.data=vec![next as i32];
                if input_count==take {ent.items[0]=None;} else if let Some(s)=ent.items[0].as_mut(){let _=s.set_count(s.count()-take);}
                if made>0 {
                    if let Some(s)=ent.items[1].as_mut(){let _=s.set_count(s.count()+made);}
                    else {ent.items[1]=make(h,out,made);}
                }
            },
            0 => {
                if ent.items.len()<82 {ent.items.resize(82,None);}
                let g=grid(h,&ent.items[..81]);
                let out=rules::shaped(&g).or_else(||rules::shapeless(&g));
                let index=out.and_then(rules::output_index).map_or(0,|i|i as i32+1);
                if ent.data.get(1)==Some(&index) && ent.items[81].is_none() {*e.reply=BlockEntityTickReply::Unchanged;return}
                ent.items[81]=None;
                ent.data=vec![0,index];
            },
            _ => {*e.reply=BlockEntityTickReply::Unchanged;}
        }
    }
}


fn add_recipe_book(event:&mut mod_api::RecipeBookCategoriesEvent<'_>,host:&dyn Host,book:mod_api::RecipeBookTypeKey,
    category_id:&str,target_menu:&str,search_group:&str,recipe_type:&str,prefix:&str,station:&str) {
    let recipes=host.recipes_of_type(recipe_type);
    let mut displays=Vec::new();
    for r in recipes.iter() {
        if !r.id.starts_with(prefix) {continue}
        let Some(result)=r.json.get("result").and_then(|v|v.as_str()).map(str::to_owned) else{continue};
        let width=r.json.get("width").and_then(|v|v.as_u64()).unwrap_or(0) as u32;
        let height=r.json.get("height").and_then(|v|v.as_u64()).unwrap_or(0) as u32;
        let Some(cell_values)=r.json.get("cells").and_then(|v|v.as_array()) else{continue};
        let cells:Vec<String>=cell_values.iter().map(|v|v.as_str().unwrap_or("").to_owned()).collect();
        let result_slot=mod_api::RecipeSlotDisplay::Item(result);
        let station=mod_api::RecipeSlotDisplay::Item(station.to_owned());
        if width>0 && height>0 {
            if cells.len()!=(width*height) as usize {continue}
            let ingredients:Vec<_>=cells.iter().map(|c| if c.is_empty() {mod_api::RecipeSlotDisplay::Empty} else {mod_api::RecipeSlotDisplay::Item(c.clone())}).collect();
            let place:Vec<_>=cells.iter().map(|c| if c.is_empty() {None} else {Some(mod_api::Ingredient::of(vec![c.clone()]))}).collect();
            displays.push(mod_api::RecipeBookDisplayEntry {
                recipe:r.id.clone(),
                displays:vec![mod_api::RecipeBookDisplay::Shaped {width,height,ingredients,result:result_slot,station}],
                placement:Some(mod_api::PlacementInfo {cells:place,shape:Some([width as u16,height as u16])}),
            });
        } else {
            let items:Vec<String>=cells.into_iter().filter(|c| !c.is_empty()).collect();
            if items.is_empty() {continue}
            let ingredients:Vec<_>=items.iter().map(|c|mod_api::RecipeSlotDisplay::Item(c.clone())).collect();
            let place:Vec<_>=items.iter().map(|c|Some(mod_api::Ingredient::of(vec![c.clone()]))).collect();
            displays.push(mod_api::RecipeBookDisplayEntry {
                recipe:r.id.clone(),
                displays:vec![mod_api::RecipeBookDisplay::Shapeless {ingredients,result:result_slot,station}],
                placement:Some(mod_api::PlacementInfo {cells:place,shape:None}),
            });
        }
    }
    if displays.is_empty() {return}
    event.categories.push(mod_api::RecipeBookCategory {
        id:category_id.to_owned(),
        recipe_type:recipe_type.to_owned(),
        icon:station_id(target_menu).to_owned(),
        target_menu:target_menu.to_owned(),
        book,
        search_group:search_group.to_owned(),
        displays,
    });
}
fn station_id(target_menu:&str)->&str { target_menu }

#[mod_api::horizon_mod]
impl Hooks for Avaritia {
    fn block_drops(&self,_:&dyn mod_api::LevelHost,e:&mut mod_api::BlockDropsEvent<'_>) -> Flow {
        if let Some(uuid)=e.breaker {
            if let Ok(mut active)=HARVEST.lock() {
                if let Some(drops)=active.get_mut(&uuid) {
                    drops.extend(e.drops.drain(..).map(|d|d.stack));
                }
            }
        }
        Flow::Continue
    }
    fn item_expire(&self,_:&mut dyn ServerHost,e:&mut mod_api::ItemExpireEvent<'_>) {
        let name=e.stack.item();
        if self.sword.get().is_some_and(|s|*s==name) {e.extra_life=e.extra_life.max(32766);}
    }
    fn hears_projectile_impacts(&self,_:&dyn Host,e:&mut mod_api::HearsProjectileImpactsEvent) {
        e.hears=true;
    }
    fn projectile_impact(&self,host:&mut dyn ServerHost,e:&mut mod_api::ProjectileImpactEvent<'_>) -> Flow {
        if e.kind=="avaritia:endest_pearl" {
            let pos=std::array::from_fn(|i|e.at[i]+e.face[i] as f64*0.25);
            let _=host.summon(e.dimension,"avaritia:gaping_void",pos,void_nbt());
            if let Some(p)=host.entity(e.projectile) {p.discard(host);}
            return Flow::Cancel
        }
        if e.kind=="minecraft:arrow" && e.entity.is_none() {
            let Some(p)=host.entity(e.projectile) else{return Flow::Continue};
            if !p.tags(&*host).is_some_and(|tags|tags.iter().any(|t|t=="avaritia_heaven")) {return Flow::Continue}
            let _=p.remove_tag(host,"avaritia_heaven");
            let owner=host.entity(e.owner).and_then(|o|o.uuid(host));
            for i in 0..10 {
                let angle=i as f64*std::f64::consts::TAU/10.;
                let pos=[e.at[0]+angle.sin()*0.5,e.at[1]+25.,e.at[2]+angle.cos()*0.5];
                let motion=[angle.cos()*0.18,-(0.15+((i*7%10) as f64/10.)*1.85),angle.sin()*0.18];
                let _=host.summon(e.dimension,"minecraft:arrow",pos,arrow_nbt(motion,owner));
            }
        }
        Flow::Continue
    }
    fn entity_join_level(&self,host:&mut dyn ServerHost,e:&mut mod_api::EntityJoinLevelEvent<'_>) -> Flow {
        if e.kind=="minecraft:player" {
            // A world switch in the same game session must grant the recipes again.
            if let Some(uuid)=host.entity(e.entity).and_then(|o|o.uuid(host)) {
                if let Ok(mut set)=self.recipe_granted.lock(){set.remove(&uuid);}
            }
        }
        if e.kind=="avaritia:gaping_void" {
            ACTIVE_VOIDS.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            // The registered entity renderer replaces the zombie's own drawing, so the void must
            // NOT be set invisible: an invisible entity is culled before any renderer runs, which
            // left the whole animation unseen. Its shadow is already off (shadow_radius 0).
            if let Some(entity)=host.entity(e.entity) {
                let _=entity.set_silent(host,true);
            }
        }
        Flow::Continue
    }
    fn entity_tick_listened(&self,_:&mut dyn ServerHost,e:&mut mod_api::EntityTickListenedEvent) {
        if ACTIVE_VOIDS.load(std::sync::atomic::Ordering::Relaxed)>0 {e.listened=true;}
    }
    fn entity_tick_post(&self,host:&mut dyn ServerHost,e:&mut mod_api::EntityTickPostEvent<'_>) {
        if e.kind!="avaritia:gaping_void" {return}
        let Some(entity)=host.entity(e.entity) else{return};
        let Some(pos)=entity.position(&*host) else{return};
        let Some(level)=host.level(e.dimension) else{return};
        let holder=mod_api::Holder::Entity(e.entity);
        let age=VOID_AGE.get_existing(host,holder).ok().flatten().unwrap_or(0);
        if age==0 {
            let _=level.play_sound(host,"avaritia:gaping_void",pos,mod_api::SoundSource::Hostile,0.5,1.);
            let _=entity.set_no_gravity(host,true);
            let _=entity.set_silent(host,true);
            let _=entity.set_invulnerable(host,true);
            if let Some(mob)=host.mob(entity) {let _=mob.set_no_ai(host,true);}
        }
        // Also bound the carrier's lifetime if the saved attachment is unavailable.
        if age>=186 || entity.tick_count(&*host).is_some_and(|n|n>=200) {
            let settings=mod_api::ExplosionSettings {
                block_particles:Some(Vec::new()), sound:Some("avaritia:gaping_void".into()), ..Default::default()
            };
            let _=level.explode(host,Some(entity),pos,6.,false,mod_api::ExplosionInteraction::None,settings);
            entity.discard(host);
            let _=VOID_AGE.remove(host,holder);
            let _=VOID_CURSOR.remove(host,holder);
            return
        }
        let _=VOID_AGE.set(host,holder,age+1);
        let radius=void_scale(age)*0.5;
        // Apply the accumulated pull every four ticks to reduce world queries.
        if age%4==0 {
        let min=pos.map(|v|v-20.);
        let max=pos.map(|v|v+20.);
        for target in level.entities_in(&*host,min,max).unwrap_or_default() {
            if target.id()==entity.id() {continue}
            let player_abilities=if target.kind(&*host).is_some_and(|k|k.id(&*host)=="minecraft:player") {
                target.uuid(host).and_then(|uuid|host.player(uuid)).and_then(|p|p.abilities(&*host))
            } else {None};
            if player_abilities.as_ref().is_some_and(|a|a.instabuild && a.invulnerable) {continue}
            let Some(p)=target.position(&*host) else{continue};
            let d=std::array::from_fn::<_,3,_>(|i|pos[i]-p[i]);
            let len=d.iter().map(|x|x*x).sum::<f64>().sqrt();
            if len<=0.001 || len>20. {continue}
            let strength=(1.-len/20.).powi(2)*0.075*radius*4./len;
            let _=target.push(host,d.map(|v|v*strength));
            if len<=radius*0.95 && host.living(target).is_some() && !player_abilities.as_ref().is_some_and(|a|a.instabuild) {
                let _=target.hurt(host,"minecraft:magic",3.,Some(entity),Some(entity));
            }
        }
        }
        // Spread block reads and updates over ticks. Large bursts of block
        // drops and neighbour updates previously stalled the server thread.
        if age%4==0 {
            let cursor=VOID_CURSOR.get_existing(host,holder).ok().flatten().unwrap_or(0).max(0) as usize;
        if age%12==0 || cursor>0 {
            use mod_api::HostBlockStates;
            let floor=pos.map(|v|v.floor() as i32);
            let facts=host.block_states();
            let mut blocks=Vec::new();
            let offsets=void_offsets();
            let mut i=cursor.min(offsets.len());
            let end=(i+64).min(offsets.len());
            while i<end && blocks.len()<1 {
                let [x,y,z]=offsets[i];
                i+=1;
                if (x*x+y*y+z*z) as f64>(radius*0.95).powi(2) {i=offsets.len();break}
                let p=[floor[0]+x,floor[1]+y,floor[2]+z];
                if let Some(state)=level.block_state(&*host,p) {
                    let name=state.block().id(&*host);
                    if !matches!(name.as_str(),"minecraft:air"|"minecraft:cave_air"|"minecraft:void_air")
                        && facts.explosion_resistance(state).is_some_and(|v|v<=10.) {blocks.push(p);}
                }
            }
            let next=if i>=offsets.len() {0} else {i as i32};
            if next!=cursor as i32 {let _=VOID_CURSOR.set(host,holder,next);}
            for p in blocks {let _=level.destroy_block(host,p,true,None,false);}
        }
        }
        if age%8==0 {
        if let Some(&key)=self.portal.get() {
            let _=level.send_particles(host,&mod_api::ParticleOptions::simple(key),None,pos,[radius*0.25;3],0.1,2);
        }
        }
    }
    fn living_drops(&self,host:&mut dyn ServerHost,e:&mut mod_api::LivingDropsEvent<'_>) -> Flow {
        if e.kind!="minecraft:skeleton" {return Flow::Continue}
        let Some(attacker)=host.entity(e.source.causing as u32).and_then(|e|host.living(e)) else{return Flow::Continue};
        if !attacker.equipment(&*host,EquipmentSlot::MainHand).is_some_and(|s|id(&*host,&s)=="avaritia:skull_sword") {return Flow::Continue}
        let Some(pos)=host.entity(e.entity).and_then(|e|e.position(&*host)) else{return Flow::Continue};
        let mut found=false;
        for drop in e.drops.iter_mut() {
            if id(&*host,&drop.stack)=="minecraft:skeleton_skull" {
                if let Some(skull)=make(&*host,"minecraft:wither_skeleton_skull",1) {drop.stack=skull;found=true;}
            } else if id(&*host,&drop.stack)=="minecraft:wither_skeleton_skull" {found=true;}
        }
        if !found {
            if let Some(stack)=make(&*host,"minecraft:wither_skeleton_skull",1) {
                e.drops.push(mod_api::ItemDrop::new(stack,pos,[0.,0.15,0.],10));
            }
        }
        Flow::Continue
    }
    fn living_get_projectile(&self,side:HostSide,e:&mut mod_api::LivingGetProjectileEvent<'_>) {
        let host:&dyn Host=match side {HostSide::Server(h)=>&*h,HostSide::Client(h)=>h};
        if id(host,e.weapon)=="avaritia:infinity_bow" {
            *e.projectile=make(host,"minecraft:arrow",1);
        }
    }
    fn entity_shoot_bow(&self,host:&mut dyn ServerHost,e:&mut mod_api::EntityShootBowEvent<'_>) {
        let Some(player)=host.player(e.player) else{return};
        let Some(living)=host.living(player.entity()) else{return};
        let holding=[EquipmentSlot::MainHand,EquipmentSlot::OffHand].into_iter()
            .any(|slot|living.equipment(&*host,slot).is_some_and(|s|id(&*host,&s)=="avaritia:infinity_bow"));
        if !holding {return}
        if let Some(projectile)=host.entity(e.projectile).and_then(|entity|host.projectile(entity)) {
            projectile.set_base_damage(host,20.0);
            let _=projectile.entity().add_tag(host,"avaritia_heaven");
            let _=projectile.set_pickup(host,mod_api::ArrowPickup::CreativeOnly);
        }
    }
    fn entity_leave_level(&self,_:&mut dyn ServerHost,e:&mut mod_api::EntityLeaveLevelEvent<'_>) {
        if e.kind=="avaritia:gaping_void" {
            let _=ACTIVE_VOIDS.fetch_update(std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,|n|Some(n.saturating_sub(1)));
        }
        self.full_sets.lock().unwrap().remove(&e.entity);
        self.chest_sets.lock().unwrap().remove(&e.entity);
        self.mining.lock().unwrap().remove(&e.entity);
        self.sword_blocks.lock().unwrap().remove(&e.entity);
    }
    fn player_break_speed(&self,side:HostSide,e:&mut mod_api::PlayerBreakSpeedEvent) -> Flow {
        let host:&dyn Host=match &side {HostSide::Server(h)=>&**h,HostSide::Client(h)=>*h};
        let Some(entity)=host.entity(e.player) else{return Flow::Continue};
        let Some(living)=host.living(entity) else{return Flow::Continue};
        let held=living.equipment(host,EquipmentSlot::MainHand);
        let tool=held.as_ref().map(|s|id(host,s)).unwrap_or_default();
        if matches!(tool.as_str(),"avaritia:infinity_pickaxe"|"avaritia:infinity_shovel") {
            if held.as_ref().is_some_and(tool_mode) {
                // Original hammer and destroyer use a base speed of 5.
                // Retain the engine's applied movement and status modifiers.
                e.new_speed *= 5.0/9999.0;
            }
        } else {
            // The original compensates the airborne and underwater penalties.
            let (ground,water)=(entity.on_ground(host),entity.is_in_water(host));
            if ground==Some(false) {e.new_speed*=5.0;}
            if water==Some(true) {
                let aqua=living.equipment(host,EquipmentSlot::Head).is_some_and(|s| {
                    matches!(s.components().and_then(|c|c.as_nbt().get(&"minecraft:enchantments".into())),
                        Some(Tag::Compound(c)) if c.contains_key(&"minecraft:aqua_affinity".into()))
                });
                if !aqua {e.new_speed*=5.0;}
            }
        }
        Flow::Continue
    }
    fn break_block(&self,host:&mut dyn ServerHost,e:&mut mod_api::BreakBlockEvent<'_>) -> Flow {
        if e.cancelled {return Flow::Continue}
        let Some(player)=host.players().acting_player() else{return Flow::Continue};
        let Some(living)=host.living(player.entity()) else{return Flow::Continue};
        let Some(tool)=living.equipment(&*host,EquipmentSlot::MainHand) else{return Flow::Continue};
        let name=id(&*host,&tool);
        if name=="avaritia:infinity_axe" {
            if player.entity().is_crouching(&*host)==Some(true) {return Flow::Continue}
        } else if !tool_mode(&tool) {return Flow::Continue}
        let tag=match name.as_str() {
            "avaritia:infinity_pickaxe"=>"minecraft:mineable/pickaxe",
            "avaritia:infinity_axe"=>"minecraft:logs",
            "avaritia:infinity_shovel"=>"minecraft:mineable/shovel",
            _=>return Flow::Continue,
        };
        let Some(level)=player.level(&*host) else{return Flow::Continue};
        let Some(block)=level.block(&*host,e.pos) else{return Flow::Continue};
        if host.block_in_tag(block,tag)!=Some(true) {return Flow::Continue}
        let who=player.entity().id();
        if !self.mining.lock().unwrap().insert(who) {return Flow::Continue}
        let mut targets=Vec::new();
        if name=="avaritia:infinity_axe" {
            let mut seen=std::collections::HashSet::new();
            let mut queue=std::collections::VecDeque::from([e.pos]);
            seen.insert(e.pos);
            'trees: while let Some(pos)=queue.pop_front() {
                for dx in -1..=1 {for dy in -1..=1 {for dz in -1..=1 {
                    let p=[pos[0]+dx,pos[1]+dy,pos[2]+dz];
                    if (0..3).any(|i|(p[i]-e.pos[i]).abs()>32) || !seen.insert(p) {continue}
                    let Some(b)=level.block(&*host,p) else{continue};
                    if host.block_in_tag(b,"minecraft:logs")==Some(true) && host.block_entity(level,p).is_none() {
                        targets.push(p);queue.push_back(p);
                        if targets.len()>=4096 {break 'trees}
                    }
                }}}
            }
        } else {
            let view=player.entity().view_vector(&*host).unwrap_or([0.,0.,1.]);
            let axis=(0..3).max_by(|&a,&b|view[a].abs().total_cmp(&view[b].abs())).unwrap_or(2);
            let (bottom,top)=if axis==1 {(-8,8)} else {(-1,14)};
            for y in bottom..=top {for z in -8..=8 {for x in -8..=8 {
                let p=[e.pos[0]+x,e.pos[1]+y,e.pos[2]+z];
                if p==e.pos {continue}
                if let Some(state)=level.block(&*host,p) {
                    if host.block_in_tag(state,tag)==Some(true) && host.block_entity(level,p).is_none() {targets.push(p);}
                }
            }}}
        }
        let uuid=player.uuid();
        HARVEST.lock().unwrap().insert(uuid,Vec::new());
        for pos in targets {player.destroy_block(host,pos,false);}
        let mut drops=HARVEST.lock().unwrap().remove(&uuid).unwrap_or_default();
        if name!="avaritia:infinity_axe" {
            drops.retain(|s|!matches!(id(&*host,s).as_str(),"minecraft:stone"|"minecraft:cobblestone"|"minecraft:netherrack"));
        }
        for cluster in pack_clusters(&*host,drops) {
            let _=level.pop_resource(host,e.pos,cluster);
        }
        self.mining.lock().unwrap().remove(&who);
        Flow::Continue
    }
    fn player_tick_post(&self, side:HostSide, e:&mut PlayerTickPostEvent) {
        let HostSide::Server(host)=side else{return};
        let player=e.player;
        // Custom recipe-book displays are filtered to recipes the player's book already
        // knows before the server sends the placement catalogue to the client. Custom
        // recipe types are never unlocked by vanilla advancements, so award all of our
        // crafting-table recipes once per player: then every recipe stays listed whether
        // or not the player has the materials.
        let uuid=player.uuid();
        let granted=self.recipe_granted.lock().map(|s|s.contains(&uuid)).unwrap_or(false);
        if !granted {
            let mut ids:Vec<String>=Vec::new();
            for kind in ["avaritia:extreme_crafting","avaritia:compressed_crafting"] {
                for r in host.recipes_of_type(kind).iter() {
                    if r.id.starts_with("avaritia:dire_craft/")
                        || r.id.starts_with("avaritia:double_craft/")
                        || r.id.starts_with("avaritia:triple_craft/") {
                        ids.push(r.id.clone());
                    }
                }
            }
            if !ids.is_empty() {
                let refs:Vec<&str>=ids.iter().map(String::as_str).collect();
                if player.award_recipes(&mut *host,&refs).is_some() {
                    if let Ok(mut set)=self.recipe_granted.lock(){set.insert(uuid);}
                }
            }
        }
        let Some(living)=host.living(player.entity()) else{return};
        let wearing=|slot,name:&str|living.equipment(&*host,slot).is_some_and(|s|id(&*host,&s)==name);
        {
            let blocking=living.equipment(&*host,EquipmentSlot::MainHand)
                .is_some_and(|s|id(&*host,&s)=="avaritia:infinity_sword")
                && living.used_item_hand(&*host).is_some();
            let mut set=self.sword_blocks.lock().unwrap();
            if blocking {set.insert(player.entity().id());} else {set.remove(&player.entity().id());}
        }
        let helmet=wearing(EquipmentSlot::Head,"avaritia:infinity_helmet");
        let chest=wearing(EquipmentSlot::Chest,"avaritia:infinity_chestplate");
        let legs=wearing(EquipmentSlot::Legs,"avaritia:infinity_pants");
        let boots=wearing(EquipmentSlot::Feet,"avaritia:infinity_boots");
        let full=helmet && chest && legs && boots;
        {
            let mut sets=self.full_sets.lock().unwrap();
            if full {sets.insert(player.entity().id());}
            else {sets.remove(&player.entity().id());}
        }
        // The original's numbers, one piece at a time: six armor points a helmet, twelve a
        // chestplate, sixteen leggings and six boots. Vanilla clamps the armor attribute at
        // thirty, so the whole set also brings the bonuses its wearer is meant to feel: twenty
        // more health, no knockback, and the boots' speed.
        for (attribute,id,amount,on) in [
            ("minecraft:max_health","avaritia:infinity_set_health",20.0,full),
            ("minecraft:knockback_resistance","avaritia:infinity_set_knockback",1.0,full),
            ("minecraft:movement_speed","avaritia:infinity_boots_speed",0.15,boots),
        ] {
            let Ok(id)=Identifier::parse(id) else{continue};
            let present=living.attribute_modifiers(host,attribute)
                .is_some_and(|list|list.iter().any(|m|m.id==id));
            if on && !present {
                let _=living.replace_attribute_modifier(host,attribute,
                    mod_api::AttributeModifier::new(id,amount,mod_api::AttributeOperation::AddValue),
                    mod_api::ModifierLifetime::Transient);
            } else if !on && present {
                let _=living.remove_attribute_modifier(host,attribute,&id);
            }
        }
        if full {
            if let Some(max)=living.max_health(&*host) {
                if living.health(&*host).is_some_and(|h|h<max) { let _=living.set_health(host,max); }
            }
        }
        if helmet {
            if let Some(max)=player.entity().max_air_supply(&*host) {
                if player.entity().air_supply(&*host).is_some_and(|n|n<max) {player.entity().set_air_supply(host,max);}
            }
            if player.food(&*host).is_some_and(|f|f.level<20 || f.saturation<20.) {player.set_food_level(host,20);player.set_saturation(host,20.);}
        }
        {
            let mut set=self.chest_sets.lock().unwrap();
            if chest {set.insert(player.entity().id());} else {set.remove(&player.entity().id());}
        }
        if chest {
            if let Some(effects)=living.effects(&*host) {
                for effect in effects {
                    if effect.id.category(&*host)==Some(mod_api::EffectCategory::Harmful) {living.remove_effect(host,effect.id);}
                }
            }
        }
        // The original leggings extinguish their wearer while equipped.
        if legs && player.entity().fire_ticks(&*host).is_some_and(|n|n>0) {
            let _=player.entity().extinguish_fire(host);
        }
        // The original boots carry their wearer faster (the "SANIC" tooltip), as a movement-speed
        // modifier rather than a potion: see the set bonuses above.

        let holder=mod_api::Holder::Player(player.uuid());
        if let Some(mut abilities)=player.abilities(&*host) {
            let granted=FLIGHT.get_existing(host,holder).ok().flatten().unwrap_or(0)!=0;
            if chest && !abilities.may_fly {
                abilities.may_fly=true;
                if FLIGHT.set(host,holder,1).is_ok() && !player.set_abilities(host,abilities) {
                    let _=FLIGHT.remove(host,holder);
                }
            } else if !chest && granted {
                if !abilities.instabuild && !abilities.invulnerable {
                    abilities.may_fly=false;abilities.flying=false;
                    if !player.set_abilities(host,abilities) {return}
                }
                let _=FLIGHT.remove(host,holder);
            }
        }
    }
    fn living_incoming_damage(&self,_:&mut dyn mod_api::LevelRandomHost,e:&mut mod_api::LivingIncomingDamageEvent<'_>) -> Flow {
        if self.sword_blocks.lock().unwrap().contains(&(e.entity as u32)) {return Flow::Cancel}
        let full=self.full_sets.lock().unwrap().contains(&(e.entity as u32));
        let sword=e.source.damage_type=="minecraft:player_attack" &&
            e.weapon.is_some_and(|s|Some(&s.item())==self.sword.get());
        if sword {
            e.container.set_new_damage(if full {4.} else {1_000_000.});
        } else if full && e.source.damage_type!="minecraft:generic_kill" {
            return Flow::Cancel
        }
        Flow::Continue
    }
    fn living_entity_use_item_finish(&self,side:HostSide,e:&mut LivingEntityUseItemFinishEvent<'_>) {
        let HostSide::Server(host)=side else{return};
        let effect=match id(&*host,e.stack).as_str() {
            "avaritia:ultimate_stew"=>"minecraft:regeneration",
            "avaritia:cosmic_meatballs"=>"minecraft:strength",
            _=>return,
        };
        let Some(entity)=e.entity.and_then(|n|host.entity(n as u32)) else{return};
        let Some(living)=host.living(entity) else{return};
        if let Some(key)=host.effect_key(effect) {
            living.add_effect(host,&ActiveEffect::new(key,300,1,false,true,true));
        }
    }
    fn render_player_post(&self,host:&dyn ClientHost,e:&mut mod_api::RenderPlayerPostEvent<'_>) {
        visuals::player_post(host,e);
    }
    fn register_entity_renderers(&self,_:&RegContext,e:&mut mod_api::RegisterEntityRenderersEvent<'_>) {
        e.renderers.register("avaritia:gaping_void".into(),std::sync::Arc::new(visuals::VoidRenderer));
    }
    fn register_runtime_sprites(&self,_:&RegContext,e:&mut RegisterRuntimeSpritesEvent<'_>) {
        for (name,png) in [
            ("avaritia:block/infinity_wing",include_bytes!("../assets/avaritia/textures/fallback/wing.png").as_slice()),
            ("avaritia:block/infinity_visor",include_bytes!("../assets/avaritia/textures/fallback/visor.png").as_slice()),
            ("avaritia:block/void_core",include_bytes!("../assets/avaritia/textures/fallback/void_core.png").as_slice()),
            ("avaritia:block/void_halo",include_bytes!("../assets/avaritia/textures/fallback/void_halo.png").as_slice()),
        ] {
            e.sprites.push(RuntimeSprite{atlas:TextureAtlas::Blocks,id:Identifier::parse(name).unwrap(),png:png.to_vec()});
        }
        for (name,png) in [
            ("avaritia:gui/dire_crafting_gui",include_bytes!("../assets/avaritia/textures/gui/dire_crafting_gui.png").as_slice()),
            ("avaritia:gui/neutron_collector_gui",include_bytes!("../assets/avaritia/textures/gui/neutron_collector_gui.png").as_slice()),
            ("avaritia:gui/compressor",include_bytes!("../assets/avaritia/textures/gui/compressor.png").as_slice()),
        ] {
            e.sprites.push(RuntimeSprite{atlas:TextureAtlas::Gui,id:Identifier::parse(name).unwrap(),png:png.to_vec()});
        }
    }
    fn register(&self,r:&mut dyn Registrar,_:&RegistrationContext) {
        let _=self.portal.set(r.particle_key("minecraft:portal"));

        for name in ["infinity_sword","infinity_pickaxe","infinity_shovel","infinity_axe","infinity_hoe","infinity_bow","infinity_helmet","infinity_chestplate","infinity_pants","infinity_boots"] {
            let key=r.item_key(&format!("avaritia:{name}"));
            if name=="infinity_sword" {let _=self.sword.set(key);}
            r.item_part(key,InfinityGear);
        }
        let pearl=r.item_key("avaritia:endest_pearl"); r.item_part(pearl,EndestPearl);
        let cluster=r.item_key("avaritia:matter_cluster"); r.item_part(cluster,MatterCluster);
        let skull=r.item_key("avaritia:skull_sword"); r.item_part(skull,SkullSword);
        for (kind,name) in MACHINES.iter().enumerate() {
            let block=r.block_key(&format!("avaritia:{name}"));
            r.block_part(block,Activate);
            let ty=r.block_entity_type(name).blocks(&[name]).build();
            r.block_entity_part(&ty,Machine(kind)).expect("machine type");
            let slots=match kind {0=>82,1=>1,2=>2,_=>10};
            let inputs:Vec<usize>=match kind {0=>(0..81).collect(),1=>vec![],2=>vec![0],_=>(0..9).collect()};
            let outputs=vec![slots-1];
            r.block_container(&block,ModContainer {
                slots,faces:std::array::from_fn(|_|(0..slots).collect()),inputs,outputs,
                menu:Some(format!("avaritia:{name}")), ..Default::default()
            });
            if matches!(kind, 0 | 3 | 4) {
                let (book_id, recipe_type, layout_def) = if kind==0 {
                    ("avaritia:dire_craft_book_v2", "avaritia:extreme_crafting",
                     mod_api::RecipeBookLayout::Crafting {width:9,height:9,slots:(0..81).collect(),result:81})
                } else if kind==3 {
                    ("avaritia:double_craft_book_v2", "avaritia:compressed_crafting",
                     mod_api::RecipeBookLayout::Crafting {width:3,height:3,slots:(0..9).collect(),result:9})
                } else {
                    ("avaritia:triple_craft_book_v2", "avaritia:compressed_crafting",
                     mod_api::RecipeBookLayout::Crafting {width:3,height:3,slots:(0..9).collect(),result:9})
                };
                let book=r.recipe_book_type(book_id).expect("book");
                if kind==0 {let _=self.book.set(book.clone());}
                else if kind==3 {let _=self.double_book.set(book.clone());}
                else {let _=self.triple_book.set(book.clone());}
                let (width,height,mut screen,inv_y,inv_x)=layout(kind);
                if kind==0 {
                    // The result slot is drawn and clicked by `screen_draw`/`screen_click`.
                    // Keep its geometry out of the way so its tap still reaches the button path,
                    // while this frozen geometry satisfies recipe-book validation.
                    if let Some(slot)=screen.get_mut(81) {
                        *slot=Some(mod_api::ScreenSlot { position:[-1000.,-1000.], no_item_icon:None });
                    }
                }
                let toggle=if kind==0 {[208.,6.]} else {[152.,6.]};
                let screen=Screen {width,height,slots:screen,inventory_y:inv_y,inventory_x:inv_x,
                    own_labels:true,own_background:kind<3,recipe_book:Some(book.clone()),
                    recipe_book_toggle:Some(toggle),..Default::default()};
                r.menu_recipe_book(&format!("avaritia:{name}"),&book,recipe_type,layout_def,screen)
                    .expect("workbench recipe book");
            }
        }
        r.register_recipe_type("avaritia:extreme_crafting");
        r.register_raw_recipe_serializer("avaritia:extreme_crafting_json","avaritia:extreme_crafting");
        r.register_recipe_type("avaritia:compressed_crafting");
        r.register_raw_recipe_serializer("avaritia:compressed_crafting_json","avaritia:compressed_crafting");
    }
    fn recipe_book_categories(&self, side: HostSide, event: &mut mod_api::RecipeBookCategoriesEvent<'_>) {
        let host:&dyn Host=match &side {HostSide::Server(h)=>&**h,HostSide::Client(h)=>*h};
        if let Some(book)=self.book.get().cloned() {
            add_recipe_book(event,host,book,"avaritia:dire_craft_recipes","avaritia:dire_craft","avaritia:dire_craft_search",
                "avaritia:extreme_crafting","avaritia:dire_craft/","avaritia:dire_craft");
        }
        if let Some(book)=self.double_book.get().cloned() {
            add_recipe_book(event,host,book,"avaritia:double_craft_recipes","avaritia:double_craft","avaritia:double_craft_search",
                "avaritia:compressed_crafting","avaritia:double_craft/","avaritia:double_craft");
        }
        if let Some(book)=self.triple_book.get().cloned() {
            add_recipe_book(event,host,book,"avaritia:triple_craft_recipes","avaritia:triple_craft","avaritia:triple_craft_search",
                "avaritia:compressed_crafting","avaritia:triple_craft/","avaritia:triple_craft");
        }
    }
    fn item_tooltip(&self,_host:&dyn ClientHost,e:&mut mod_api::ItemTooltipEvent<'_>) {
        if self.sword.get()!=Some(&e.stack.item()) {return}
        fn plain(text:&mod_api::Text)->String {
            let mut out=match &text.content {
                mod_api::text::TextContent::Literal(s)=>s.clone(),
                mod_api::text::TextContent::Translatable {fallback,..}=>fallback.clone().unwrap_or_default(),
                _=>String::new(),
            };
            for child in &text.children {out.push_str(&plain(child));}
            out
        }
        for (text,color) in e.lines.iter_mut() {
            let p=plain(text);
            if p.contains("攻击伤害") || p.contains("攻击力") || p.contains("Attack Damage") {
                *text=mod_api::Text::literal(" ∞ 攻击伤害");
                *color=0xffffaa00;
                break;
            }
        }
    }
}
// NCLR iOS standard library build.
