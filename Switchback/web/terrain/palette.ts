// sRGB surface colors before the directional and hemisphere lights.
export interface Palette {
  ground: string
  patch: string
  shoulder: string
  track: string
  rut: string
  shore: string
  shallow: string
  deep: string
  foam: string
  // Each set runs from shadow to sunlight.
  rock: number[]
  leaves: number[]
  tree: 'palm' | 'pine' | 'spire'
}

export const regions: Palette[] = [
  {
    ground: '#e6b66d',
    patch: '#c98648',
    shoulder: '#c28148',
    track: '#ffdc9a',
    rut: '#c19961',
    shore: '#ffebac',
    shallow: '#53ddc3',
    deep: '#048d9f',
    foam: '#d4fff0',
    rock: [0x974535, 0xc2623a, 0xe4864d, 0xffbb74],
    leaves: [0x175d4a, 0x33904c, 0x74b53e, 0xb3cf52],
    tree: 'palm',
  },
  {
    ground: '#9bb55b',
    patch: '#577d36',
    shoulder: '#94734b',
    track: '#e8be80',
    rut: '#986841',
    shore: '#bcb983',
    shallow: '#6bd9b3',
    deep: '#0c7a91',
    foam: '#e9fffa',
    rock: [0x4e5360, 0x727782, 0x979998, 0xcdc3a5],
    leaves: [0x154334, 0x1d6544, 0x408d43, 0x83ad45],
    tree: 'pine',
  },
  {
    ground: '#c8c56c',
    patch: '#6d9f4a',
    shoulder: '#9c754d',
    track: '#ffdd9f',
    rut: '#b9905d',
    shore: '#fceab0',
    shallow: '#41e1c4',
    deep: '#0683af',
    foam: '#e8ffff',
    rock: [0x674344, 0x966452, 0xb5805d, 0xd1b171],
    leaves: [0x0b5346, 0x11855c, 0x52ae47, 0xbad932],
    tree: 'palm',
  },
  {
    ground: '#c8e1f0',
    patch: '#7f9bad',
    shoulder: '#8999a9',
    track: '#eed7bd',
    rut: '#987f6b',
    shore: '#d7faff',
    shallow: '#7fd4f7',
    deep: '#247bb1',
    foam: '#f0ffff',
    rock: [0x384660, 0x637795, 0x96b3c5, 0xeefafa],
    leaves: [0x0c3737, 0x155a5a, 0x3f9380, 0xf3fffd],
    tree: 'pine',
  },
  {
    ground: '#84615b',
    patch: '#382b35',
    shoulder: '#5f3931',
    track: '#db9664',
    rut: '#71423a',
    shore: '#4a3340',
    shallow: '#f64c1a',
    deep: '#ffb11e',
    foam: '#ffeb82',
    rock: [0x2b2537, 0x433549, 0x665064, 0x96655d],
    leaves: [0x4c2933, 0x793442, 0xc65538, 0xff9124],
    tree: 'spire',
  },
  {
    ground: '#ae8096',
    patch: '#75375f',
    shoulder: '#80505c',
    track: '#f0b689',
    rut: '#925767',
    shore: '#dfb7c5',
    shallow: '#7ed2e7',
    deep: '#4a56ab',
    foam: '#c2f4ff',
    rock: [0x432f5d, 0x754571, 0xad5d85, 0xee9396],
    leaves: [0x1c425a, 0x206b6d, 0x469282, 0x8ac088],
    tree: 'palm',
  },
]
