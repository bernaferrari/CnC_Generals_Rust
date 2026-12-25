/// <reference types="@webgpu/types" />
// The scene uses GLSL and depth textures. Resolve its display-space frame in
// WebGPU without a CPU pixel readback. Keep the WebGL canvas underneath, so
// device loss or a blocked canvas copy can fall back immediately.
const shader = /* wgsl */ `
@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;

@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  let pos = array<vec2f, 3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
  return vec4f(pos[i],0,1);
}
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.2126,0.7152,0.0722)); }
fn readAt(uv: vec2f) -> vec3f { return textureSampleLevel(frame,linear,uv,0.0).rgb; }

@fragment fn fragment(@builtin(position) p: vec4f) -> @location(0) vec4f {
  let d = 1.0 / vec2f(textureDimensions(frame));
  let uv = p.xy * d;
  let c = readAt(uv);
  let n = readAt(uv - vec2f(0,d.y));
  let s = readAt(uv + vec2f(0,d.y));
  let w = readAt(uv - vec2f(d.x,0));
  let e = readAt(uv + vec2f(d.x,0));
  let lo = min(c,min(min(n,s),min(w,e)));
  let hi = max(c,max(max(n,s),max(w,e)));
  let span = luma(hi-lo);
  let contrast = smoothstep(0.08,0.30,span);
  // A bounded detail boost recovers low-contrast terrain texture. At hard
  // silhouette edges, sample along the tangent instead of across the edge.
  let detail = c - 0.25 * (n+s+w+e);
  let crisp = clamp(c + detail * 0.28,lo,hi);
  let tangent = vec2f(luma(n-s),luma(e-w));
  let dir = tangent * d / max(0.06,length(tangent));
  let a = 0.5 * (readAt(uv-dir*0.45) + readAt(uv+dir*0.45));
  let b = 0.5 * (readAt(uv-dir*1.35) + readAt(uv+dir*1.35));
  let stable = 1.0 - smoothstep(0.06,0.22,abs(luma(b-a)));
  let edge = mix(a,b,0.36*stable);
  return vec4f(mix(crisp,clamp(edge,lo,hi),contrast*0.86),1);
}`;

export interface WebGpuResolve {
  readonly active: boolean;
  present: (enabled: boolean) => void;
  dispose: () => void;
}

export async function createWebGpuResolve(source: HTMLCanvasElement): Promise<WebGpuResolve | undefined> {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' });
  if (!adapter) return;
  const view = document.createElement('canvas');
  const context = view.getContext('webgpu');
  if (!context) return;
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const module = device.createShaderModule({ code: shader });
  const pipeline = await device.createRenderPipelineAsync({
    layout: 'auto',
    vertex: { module, entryPoint: 'vertex' },
    fragment: { module, entryPoint: 'fragment', targets: [{ format }] },
  }).catch(error => { device.destroy(); throw error; });
  const sampler = device.createSampler({ magFilter: 'linear', minFilter: 'linear' });
  let input: GPUTexture | undefined;
  let group: GPUBindGroup | undefined;
  let active = true;
  view.className = 'webgpu-resolve';
  view.setAttribute('aria-hidden', 'true');
  view.hidden = true;
  source.after(view);

  function dispose(): void {
    if (!active) return;
    active = false;
    view.remove();
    input?.destroy();
    context?.unconfigure();
    device.destroy();
  }

  void device.lost.then(dispose);
  device.addEventListener('uncapturederror', e => {
    console.warn('WebGPU presentation disabled', e.error.message);
    dispose();
  });
  return {
    get active() { return active; },
    present(enabled) {
      if (!active) return;
      if (!enabled) { view.hidden = true; return; }
      const { width, height } = source;
      try {
        if (!input || width !== view.width || height !== view.height) {
          input?.destroy();
          view.width = width;
          view.height = height;
          context.configure({ device, format, alphaMode: 'opaque' });
          input = device.createTexture({
            size: [width, height], format: 'rgba8unorm',
            usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT,
          });
          group = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: [
            { binding: 0, resource: input.createView() }, { binding: 1, resource: sampler },
          ] });
        }
        device.queue.copyExternalImageToTexture({ source }, { texture: input }, [width, height]);
        const encoder = device.createCommandEncoder();
        const pass = encoder.beginRenderPass({ colorAttachments: [{
          view: context.getCurrentTexture().createView(), loadOp: 'clear', storeOp: 'store',
          clearValue: [0, 0, 0, 1],
        }] });
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, group!);
        pass.draw(3);
        pass.end();
        device.queue.submit([encoder.finish()]);
        view.hidden = false;
      } catch (error) {
        console.warn('WebGPU canvas copy unavailable', error);
        dispose();
      }
    },
    dispose,
  };
}
