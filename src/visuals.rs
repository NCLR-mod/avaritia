use mod_api::{BlockEntityDrawContext, EntityRenderState, EntityRenderer, ClientHost, RenderPlayerPostEvent, EquipmentSlot};
use std::f32::consts::{PI, TAU};

const UV:[f32;4]=[0.,0.,16.,16.];
const FULL:u32=0x00f0_00f0;

fn both(draw:&mut dyn BlockEntityDrawContext, sprite:&str, p:[[f32;3];4], color:u32) {
    draw.quad(sprite,p,UV,color);
    draw.quad(sprite,[p[3],p[2],p[1],p[0]],[16.,0.,0.,16.],color);
}

// Lightweight crossed halo and low-poly core replace the original custom shader.
pub struct VoidRenderer;
impl EntityRenderer for VoidRenderer {
    fn submit(&self,e:&EntityRenderState,draw:&mut dyn BlockEntityDrawContext)->Result<(),String> {
        let t=e.age+e.partial;
        let life=(t/186.).clamp(0.,1.);
        // Open fast over the first 85% of its life, then be swallowed again, instead of
        // creeping up to full size and blinking out on the last frame.
        let scale=if life<0.85 {
            let x=life/0.85; 1.-(1.-x).powi(3)
        } else {
            let x=(life-0.85)/0.15; (1.-x).max(0.).powi(2)
        };
        // A slow breath keeps the sphere from reading as a still picture.
        let breath=1.+0.04*(t*0.85).sin();
        let r=(5.*scale*breath).max(0.02);
        let light=draw.light(); draw.set_light(FULL);
        let point=|lat:f32,lon:f32| [r*lat.cos()*lon.cos(),r*lat.sin(),r*lat.cos()*lon.sin()];
        // The core turns on its own vertical axis and rocks gently as it swallows the world.
        draw.push();
        draw.rotate_about([0.,1.,0.],t*15.,[0.,0.,0.]);
        draw.rotate_about([1.,0.,0.],(t*0.06).sin()*14.,[0.,0.,0.]);
        for i in 0..3 {
            let a=-PI/2.+PI*i as f32/3.;
            let b=-PI/2.+PI*(i+1) as f32/3.;
            for j in 0..6 {
                let c=TAU*j as f32/6.;let d=TAU*(j+1) as f32/6.;
                draw.quad("avaritia:block/void_core",[point(b,c),point(a,c),point(a,d),point(b,d)],UV,0xffffff);
            }
        }
        draw.pop();
        let h=r*1.42;
        // Three halo rings sweep about different axes at different speeds, which reads as a
        // vortex; the two colours now blend smoothly instead of jumping every four ticks.
        // Original Avaritia RenderGapingVoid grayscale: white flash opening, black sphere with
        // dark halo for most of the life, then fading back to white as it collapses.
        let f=((life-0.95)/0.05).max(0.);
        let g=(f.max(1.-life*30.).clamp(0.,1.)*255.) as u32;
        let tint=(g<<16)|(g<<8)|g;
        for plane in 0..3 {
            let pts=[[-h,h],[ -h,-h],[h,-h],[h,h]].map(|[x,y]|match plane {
                0=>[x,y,0.],1=>[0.,y,x],_=>[x,0.,y],
            });
            let (axis,speed)=match plane {0=>([0.,1.,0.],34.),1=>([1.,0.,0.],-27.),_=>([0.,0.,1.],20.)};
            draw.push();
            draw.rotate_about(axis,t*speed,[0.,0.,0.]);
            both(draw,"avaritia:block/void_halo",pts,tint);
            draw.pop();
        }
        draw.set_light(light);
        Ok(())
    }
}

// 0xRRGGBB blend by `k` (0 is `a`, 1 is `b`).
fn blend(a:u32,b:u32,k:f32)->u32 {
    let ch=|s:u32|{let x=((a>>s)&0xff) as f32; x+(((b>>s)&0xff) as f32-x)*k};
    ((ch(16) as u32)<<16)|((ch(8) as u32)<<8)|(ch(0) as u32)
}
// Read equipment from the client world so other players also receive the effect.
pub fn player_post(host:&dyn ClientHost,e:&mut RenderPlayerPostEvent<'_>) {
    // Equipment changes at tick speed. Avoid guest host calls every render frame.
    thread_local! {
        static CACHE:std::cell::RefCell<std::collections::HashMap<u32,(i32,bool,bool)>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    let bucket=(e.player.age as i32).div_euclid(5);
    let cached=CACHE.with(|c|c.borrow().get(&e.player.id).copied());
    let (chest,helmet)=if let Some((b,chest,helmet))=cached.filter(|v|v.0==bucket) {
        let _=b; (chest,helmet)
    } else {
        let Some(living)=host.entity(e.player.id).and_then(|v|host.living(v)) else {return};
        let wearing=|slot,name:&str|living.equipment(host,slot).is_some_and(|s|s.item().id(host)==name);
        let chest=wearing(EquipmentSlot::Chest,"avaritia:infinity_chestplate");
        let helmet=wearing(EquipmentSlot::Head,"avaritia:infinity_helmet");
        CACHE.with(|c| {
            let mut c=c.borrow_mut();
            if c.len()>=256 {c.clear();}
            c.insert(e.player.id,(bucket,chest,helmet));
        });
        (chest,helmet)
    };
    if !chest && !helmet {return}
    let draw=&mut *e.draw;
    let light=draw.light();draw.set_light(FULL);
    if chest && !e.player.on_ground && e.player.death_time==0 {
        let flap=(e.player.age*0.14).sin()*0.10;
        for side in [-1f32,1.] {
            let root=side*0.08;
            let pts=[
                [root,1.67,-0.16],
                [root,0.98,-0.16],
                [side*1.42,1.03+flap,-0.78],
                [side*1.42,2.25+flap,-0.78],
            ];
            both(draw,"avaritia:block/infinity_wing",pts,0xffffff);
        }
    }
    if helmet && e.parts.and_then(|p|p.get(mod_api::HumanoidPart::Head)).is_some_and(|p|p.visible) {
        // Armour outer layers inflate the head cube by one texel (1/16 block on every
        // side): the helmet front face spans x,z ±0.3125 and y 1.4375..2.0625, at z=+0.3125.
        // Draw the visor just in front of that face and unlit so the eyes in the helmet's
        // transparent openings glow. The visor texture is transparent except for the two
        // 4x2 eye blocks that map exactly onto the two 2x1 openings (UV x9,10 and x13,14,
        // row 11 of the 8x8 face), so nothing paints over the opaque helmet.
        let t=e.player.age as f32*0.16;
        let ch=|phase:f32| (0.62+0.38*(t+phase).sin()).clamp(0.,1.);
        let tint=((ch(0.)*255.) as u32)<<16|((ch(2.094)*255.) as u32)<<8|(ch(4.188)*255.) as u32;
        draw.push();
        let pivot=[0.,1.5,0.];
        draw.rotate_about([0.,1.,0.],-e.player.head_yaw,pivot);
        draw.rotate_about([1.,0.,0.],e.player.pitch,pivot);
        draw.unlit(true);
        both(draw,"avaritia:block/infinity_visor",
            [[-0.3125,2.0625,0.32],[-0.3125,1.4375,0.32],[0.3125,1.4375,0.32],[0.3125,2.0625,0.32]],tint);
        draw.unlit(false);
        draw.pop();
    }
    draw.set_light(light);
}
