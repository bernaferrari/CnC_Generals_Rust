import { LoadingManager, type WebGLRenderer } from 'three';
import { KTX2Loader } from 'three/addons/loaders/KTX2Loader.js';
import js from 'three/examples/jsm/libs/basis/basis_transcoder.js?url';
import wasm from 'three/examples/jsm/libs/basis/basis_transcoder.wasm?url';

export function compressedLoader(renderer: WebGLRenderer) {
  const manager = new LoadingManager();
  manager.setURLModifier(url => url === 'basis_transcoder.js' ? js :
    url === 'basis_transcoder.wasm' ? wasm : url);
  return new KTX2Loader(manager).setWorkerLimit(2).detectSupport(renderer);
}
