@group(0) @binding(0) var surfaces: texture_2d_array<f32>;
@group(0) @binding(1) var linear_repeat: sampler;
struct Out {
 @builtin(position) pos: vec4f,
 @location(0) @interpolate(flat) color: vec4f,
 @location(1) uv: vec3f,
}
@vertex fn vs(@location(0) p: vec3f,@location(1) c:vec4f,@location(2) uv:vec3f)->Out {
 return Out(vec4f(p,1),c,uv);
}
struct Fragment {
 @location(0) color: vec4f,
 @builtin(frag_depth) depth: f32,
}
@fragment fn fs(i:Out)->Fragment {
 let p=i.uv.xy;
 let grain=fract(sin(dot(floor(p*150.),vec2f(32.7,57.19)))*2731.73);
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
    let water=mix(i.color.rgb,vec3f(0.15,0.71,0.72),1./(1.+d*d*5.));
    let foam=0.49*(1.-smoothstep(0.,0.12,d))+0.11*(1.-smoothstep(0.,0.026,abs(d-0.18)));
    return Fragment(vec4f(water*(0.96+grain*0.09)+foam,1.),i.pos.z);
 }
 let texel=textureSampleLevel(surfaces,linear_repeat,p,i32(i.uv.z+0.5),0.);
 if texel.a<0.28 {discard;}
 if i.color.a<0.5 {
    return Fragment(vec4f(0.,0.,0.,i.color.a),i.pos.y*i.color.r+i.color.g);
 }
 var surface=i.color.rgb*texel.rgb;
 if i.uv.z==0. && dot(p,p)>0. {
    let strata=sin(p.x*18.+sin(p.y*9.))*cos(p.y*14.+sin(p.x*11.));
    surface*=0.95+0.07*strata+0.12*(grain-0.5);
 }
 return Fragment(vec4f(surface,i.color.a),i.pos.z);
}
