@group(0) @binding(0) var surfaces: texture_2d_array<f32>;
@group(0) @binding(1) var linear_repeat: sampler;
struct Out {
 @builtin(position) pos: vec4f,
 @location(0) color: vec4f,
 @location(2) @interpolate(flat) plane: vec2f,
 @location(1) uv: vec3f,
}
@vertex fn vs(@location(0) p: vec3f,@location(1) c:vec4f,@location(2) uv:vec3f)->Out {
 return Out(vec4f(p,1),c,c.rg,uv);
}
struct Fragment {
 @location(0) color: vec4f,
 @builtin(frag_depth) depth: f32,
}
fn valley(p:vec2f)->vec3f{
 let noise=textureSampleLevel(surfaces,linear_repeat,p*0.28,5,0.).rgb;
 let grass=textureSampleLevel(surfaces,linear_repeat,p*0.46,1,0.).rgb;
 let rocks=textureSampleLevel(surfaces,linear_repeat,p*0.69,3,0.).rgb;
 let dirt=textureSampleLevel(surfaces,linear_repeat,p*0.86,2,0.).rgb;
 let g=dot(grass,vec3f(0.32,0.53,0.15));
 let n=noise.x*0.57+g*0.43;
 let ridge=abs(p.y+0.3*sin(p.x*3.))+n*1.6;
 let shelf=0.5+0.22*sin(p.x*3.+p.y*5.)+0.23*sin(p.y*3.-p.x*2.+n*2.);
 let bank=abs(p.x-0.21*sin(p.y*1.7)-p.y*0.11)+0.19*(n-0.5);
 var c=mix(grass*vec3f(0.62,0.86,0.79),noise*vec3f(0.75,0.84,0.61),smoothstep(0.33,1.14,shelf+n*0.18));
 c=mix(c,rocks*vec3f(0.83,0.8,0.75),smoothstep(3.15,3.72,ridge));
 c*=0.93+0.11*shelf+0.09*sin(p.y*2.+p.x*1.2);
 c=mix(c,dirt*vec3f(1.06,1.03,0.87),1.-smoothstep(0.39,0.665,bank));
 let ripple=sin(p.y*131.+p.x*29.+8.*rocks.x)*0.03;
 let river=mix(vec3f(0.035,0.19,0.23),vec3f(0.25,0.59,0.51),smoothstep(0.,0.39,bank))+ripple+0.19*(n-0.5);
 c=mix(river+vec3f(0.26)*(1.-smoothstep(0.,0.044,abs(bank-0.395))),c,smoothstep(0.34,0.425,bank));
 let x=p.x;
 let y=0.64*sin(x*1.46)*smoothstep(0.61,1.487193,abs(x));
 let d=abs(p.y-y);
 let side=abs(abs(x)-2.1+0.09*sin(p.y*4.));
 if x*p.y>0. && abs(p.y)<1.64 && side<0.20 {c=mix(c,dirt*0.89,1.-smoothstep(0.07,0.18,side+n*0.05));}
 let bridge=abs(x)<0.67;
 if !bridge{c=mix(c,noise*vec3f(1.23,1.08,0.93),1.-smoothstep(0.23,0.51,d+0.11*(n-0.5)));}
 let asphalt=vec3f(0.26,0.26,0.245)*(0.55+n*0.88)+0.05*rocks;
 c=mix(c,asphalt,1.-smoothstep(0.214,0.226,d));
 if d<0.011 && fract(x*3.3)<0.59 {c=mix(c,vec3f(0.98,0.74,0.33),n+0.28);}
 if abs(d-0.18)<0.007 {c=mix(c,vec3f(0.94,0.90,0.76),n+0.18);}
 if bridge && abs(d-0.24)<0.024 {c=vec3f(0.54,0.51,0.43)+0.12*sin(x*40.);}
 let sky = 0.51+0.23*sin(1.5*p.x+p.y*0.9)+0.24*sin(p.y*2.7-0.6*p.x+0.5*sin(p.x*2.));
 let tint=mix(vec3f(0.62,0.78,0.87),vec3f(1.06,1.,0.93),smoothstep(0.,0.85,sky));
 let vignette=1.-0.49*smoothstep(2.1,4.3,abs(p.y));
 return c*tint*vignette;
}

@fragment fn fs(i:Out)->Fragment {
 let p=i.uv.xy;
 let grain=fract(sin(dot(floor(p*150.),vec2f(32.7,57.19)))*2731.73);
 if i.uv.z < -9. {
    let h=i.color.a-1.;
    let stone=textureSampleLevel(surfaces,linear_repeat,p*0.55,3,0.).rgb;
    let crest=mix(vec3f(0.33,0.33,0.31),vec3f(0.64,0.63,0.60),smoothstep(0.22,0.95,h));
    let rock=crest*i.color.rgb*(0.52+stone*0.81);
    return Fragment(vec4f(mix(valley(p),rock,smoothstep(0.,0.34,h)),1.),i.pos.z);
 }
 if i.uv.z<0. {
    // The nearest coastal cell can switch at an inset corner.
    // Measuring both neighbors prevents a seam along their bisector.
    let r=-i.uv.z;
    let u=abs(p);
    let a=vec2f(0.8660254,0.5);
    let b=vec2f(-0.5,0.8660254);
    var dist=100.;
    for(var j=0.;j<=r;j+=1.){
        let v=abs(u-1.73205*(r*0.8660254*a+(j-r*0.5)*b));
        let w=abs(u-vec2f((j-r*0.5)*1.73205,1.5*r));
        dist=min(dist,min(max(v.x,dot(v,vec2f(0.5,0.8660254))),max(w.x,dot(w,vec2f(0.5,0.8660254))))-0.86);
    }
    let d=max(0.,dist+0.022*sin(p.x*15.+p.y*9.)+0.019*cos(p.y*22.));
    let water=mix(i.color.rgb,vec3f(0.15,0.63,0.62),1./(1.+d*d*5.));
    let foam=0.29*(1.-smoothstep(0.,0.095,d))+0.06*(1.-smoothstep(0.,0.032,abs(d-0.18)));
    return Fragment(vec4f(water*(0.96+grain*0.09)+foam,1.),i.pos.z);
 }
 let layer=i32(i.uv.z+0.5);
 if layer>=1 && layer<=7 {
    let grainUV=p*0.64;
    let detail=textureSampleLevel(surfaces,linear_repeat,grainUV,layer,0.).rgb;
    let broad=textureSampleLevel(surfaces,linear_repeat,vec2f(-p.y,p.x)*0.24,layer,0.).rgb;
    let dirt=textureSampleLevel(surfaces,linear_repeat,p*0.91,5,0.).rgb;
    let mask=smoothstep(0.29,0.70,broad.r+0.10*sin(p.y*8.+cos(p.x*4.)));
    var terrain=mix(detail,broad,0.32);
    if layer==3 {terrain=i.color.rgb*(0.57+terrain*0.94);}
    else if layer==4 {
        let rows=sin(p.x*133.+0.4*sin(p.y*3.));
        terrain=mix(terrain*vec3f(1.32,1.04,0.62),i.color.rgb,0.35)*(0.93+0.07*rows);
    }else{
        terrain=mix(terrain,dirt,0.27*(1.-mask));
        terrain=mix(terrain,i.color.rgb,0.19);
    }
    // Ground vertices encode distance from the closest hex edge and climate.
    let climate=i32(floor((i.color.a-0.95)*0.5));
    let edge=i.color.a-1.-2.*f32(climate);
    let edgeLayer=select(select(1,2,climate==1),6,climate==2);
    let verge=textureSampleLevel(surfaces,linear_repeat,p*0.51,edgeLayer,0.).rgb;
    let width=0.095+0.16*dirt.r+0.08*sin(p.x*14.+sin(p.y*17.));
    terrain=mix(verge,terrain,smoothstep(0.,width,edge));
    // Broad cool cloud shadows break up the repetition across cell boundaries.
    let cloud=sin(dot(p,vec2f(1.4,2.7))+0.82*sin(p.x*3.1))+cos(p.x*2.4-p.y);
    terrain*=mix(vec3f(0.68,0.76,0.84),vec3f(1.,0.98,0.94),smoothstep(-1.6,1.2,cloud));
    return Fragment(vec4f(terrain*(0.975+0.05*grain),1.),i.pos.z);
 }
 let texel=textureSampleLevel(surfaces,linear_repeat,p,layer,0.);
 if texel.a<0.28 {discard;}
 if i.color.a<0.5 {
    return Fragment(vec4f(0.,0.,0.,i.color.a),i.pos.y*i.plane.x+i.plane.y);
 }
 var surface=i.color.rgb*texel.rgb;
 if i.uv.z==0. && dot(p,p)>0. {
    let strata=sin(p.x*18.+sin(p.y*9.))*cos(p.y*14.+sin(p.x*11.));
    surface*=0.95+0.07*strata+0.12*(grain-0.5);
 }
 return Fragment(vec4f(surface,i.color.a),i.pos.z);
}
