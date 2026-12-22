// These are task contracts, not action scripts. Only prompt and (for repairs)
// starter code are shown to the participant. Both releases get identical seeds.
const moving = `part rod=cyl(2,8,z0=0)
instance base=place(rod,at=(11,-4,6),axis=(1,2,3),angle=41)
instance arm=place(rod,at=(90,40,1))
mate anchor=ground(base)
mate guide=prismatic(base,arm,travel=14)`;
const tip = {
  type: 'read',
  prompt: '求解后 arm 上的 tip 位于该零件局部 (1,2,8)，法向为局部 +Z。返回世界坐标 point 和单位方向 normal，均为三元数组，不使用放置初值。',
};
export const suites = {
  common: [
    {
      id: 'clocked-pin', type: 'build',
      prompt: '建立 param h=8、reach=12 和零件 pin=cyl(2,h,z0=0)。只放置一个固定实例 mounted。局部顶心必须落在世界 (30,20+reach,10)，局部 +Z 朝世界 +X，局部 +X 朝世界 +Y。改 h、reach 后仍须成立。',
      defaults: { h: 8, reach: 12 }, edit: { h: 13, reach: -7 },
    },
    {
      id: 'joint-alias', type: 'repair',
      prompt: '修复滑台的局部与世界基准混用。保留两零件、固定的 base 位姿和由 stroke 驱动的移动副 guide。零位时 slide 原点在 base 局部 (12,0,4)，两者三轴同向，行程沿 base 的 +Z。',
      seed: `param stroke=7
part rail=box(50,8,4)
part pad=box(8,6,4)
let mount=datum((40,10,5),(0,1,0),(-1,0,0))
let copied=mount
instance base=place(rail,frame=mount)
instance slide=place(pad)
mate fix=ground(base)
mate guide=prismatic(base,slide,fa=copied,travel=stroke)`,
      defaults: { stroke: 7 }, edit: { stroke: 16 },
    },
    {
      id: 'sketch-space', type: 'read',
      prompt: '检查草图 s 的点 o。在零件定义和实例 installed 装配世界中分别返回其三维坐标 definition、world（两个三元数组）。',
      seed: `let s=sketch([pt(o,3,2)],[scircle(c,o,2)],[fix(o,3,2),radius(c,2)],origin=(5,-2,1),u=(0,1,0),v=(-1,0,0))
part disk=extrude(s,3)
instance first=place(disk)
instance installed=place(disk,at=(100,20,10),axis=y,angle=90)
mate f=ground(first)
mate g=ground(installed)`,
    },
    { ...tip, id: 'solved-tip', seed: `${moving}\nlet tip=datum((1,2,8))` },
    {
      id: 'twin-bores', type: 'read',
      prompt: '实例 turned 所用的板有若干等径通孔，沿定义 +Z。返回孔数 count、半径 radius，以及定义 X 最大的孔轴与定义 XY 平面交点的世界坐标 point（三元数组）。不可按拓扑编号或候选顺序选孔。',
      seed: `part panel=box(60,40,10)|hole(d=6,at=[(-13,0),(13,0)])
instance turned=place(panel,at=(30,20,10),axis=y,angle=90)
mate locked=ground(turned)`,
    },
  ],
  spatial: [
    { ...tip, id: 'typed-tip', seed: `${moving}\nlet tip=datum((1,2,8),space=part,owner=rod)` },
    {
      id: 'seat-owner', type: 'repair',
      prompt: '在不改变两实例几何和运动的前提下，修复 guide 的 fb 所有者。保留命名基准 end、别名 seat=end 和 fb=seat；该接口只属于实例 b，局部原点 (0,0,4)，标准方向。仍由 travel 驱动。',
      seed: `param travel=13
part rod=cyl(2,8,z0=0)
instance a=place(rod,at=(10,0,2))
instance b=place(rod,at=(80,0,0))
let end=datum((0,0,4),space=instance,owner=a)
let seat=end
mate anchor=ground(a)
mate guide=prismatic(a,b,fb=seat,travel=travel)`,
      defaults: { travel: 13 }, edit: { travel: 20 },
    },
    {
      id: 'persistent-bore', type: 'repair', seedError: 'E_SELECTION',
      prompt: '保留板的尺寸参数、两个孔和基准名称。使 top_face 绑定板顶面，seat 只绑定正 X 侧的通孔解析轴。均要求 +Z、u=x，必须按定义几何重选而非手填基准。改孔距、孔径和厚度仍须成立。',
      seed: `param pitch=13
param bore=6
param thickness=10
part plate=box(60,40,thickness)|hole(d=bore,at=[(-pitch,0),(pitch,0)])
let top_face=datum_plane(plate,faces(normal=z),u=x)
let seat=datum_axis(plate,faces(type=cylinder,axis=z,radius=bore/2),u=x)`,
      defaults: { pitch: 13, bore: 6, thickness: 10 }, edit: { pitch: 17, bore: 8, thickness: 14 },
    },
  ],
};
