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
  editing: [
    {
      id:'edit-margins', type:'edit', category:'part',
      prompt:'保留居中板 panel（参数 width=64，Y 长 34，厚 5）及参数 margin=9。追加两个 Z 向直径 6 通孔，y=0，分别距两 X 端面 margin，改参后边距仍联动。仅此一件。',
      seed:'param width=64\nparam margin=9\npart panel=box(width,34,5)',
      defaults:{width:64,margin:9}, edit:{width:76,margin:12},
    },
    {
      id:'edit-sleeve', type:'edit', category:'fit',
      prompt:'已有原点居中、直径 diameter=10、高 24 的 Z 轴 shaft。添加独立参数 gap=0.25 和一件同心居中、外半径 12、高 10 的直通 sleeve；内壁到轴的单边净距始终为 gap。',
      seed:'param diameter=10\npart shaft=cyl(d=diameter,h=24)',
      defaults:{diameter:10,gap:0.25}, edit:{diameter:13,gap:0.6},
    },
    {
      id:'edit-shared', type:'edit', category:'layout',
      prompt:'固定的 left 和 right 共用居中方块 pad（20×16×6），中心 X=±pitch/2，Y=Z=0。保留 pitch=50 和 bore=4 的参数驱动，为两件各加一个居中 Z 通孔，孔径 bore，不改变装配。',
      seed:`param pitch=50; param bore=4
part pad=box(20,16,6)
instance left=place(pad,at=(-pitch/2,0,0))
instance right=place(pad,at=(pitch/2,0,0))
mate a=ground(left); mate b=ground(right)`,
      defaults:{pitch:50,bore:4}, edit:{pitch:60,bore:7},
    },
  ],
  design: [
    {
      id:'edge-margin', category:'part', type:'build',
      prompt:'只建居中矩形板 panel，宽 width=64 沿 X，长 34 沿 Y，厚 5。两个直径 6 的 Z 通孔关于 YZ 对称，中心位于 y=0，各距最近 X 端面 margin=9。width、margin 为独立参数，改参要保留边距关系。',
      defaults:{width:64,margin:9}, edit:{width:82,margin:11},
    },
    {
      id:'constant-wall', category:'part', type:'build',
      prompt:'只建中心在原点、轴向 Z 的直圆环 ring。用参数 outer=18、wall=3 表示外半径和径向壁厚，轴向总长为壁厚的两倍。改变二者后仍为同心贯通环。',
      defaults:{outer:18,wall:3}, edit:{outer:22,wall:4},
    },
    {
      id:'radial-fit', category:'fit', type:'build',
      prompt:'用独立参数 diameter=10、gap=0.25。只建直径 diameter、高 24 的圆柱 shaft 和外半径 12、高 10 的配套直通圆套 sleeve，均居中于原点，轴向 Z。保持单边径向间隙 gap，不得把它当成直径差。',
      defaults:{diameter:10,gap:0.25}, edit:{diameter:14,gap:0.4},
    },
    {
      id:'rectangular-fit', category:'fit', type:'build',
      prompt:'只建矩形滑键 key（width×8×16）与配套框 frame（40×26×6），尺寸按 XYZ，中心在原点。框上沿 Z 开居中矩形通窗，四个侧面到键的单边距离均为 gap。width=18、gap=0.5 独立可改。',
      defaults:{width:18,gap:0.5}, edit:{width:24,gap:0.75},
    },
    {
      id:'opposed-jaws', category:'layout', type:'build',
      prompt:'仅用居中长方体 jaw（depth×20×6）定义放置两个固定实例 left、right，不旋转。两者沿世界 X 对称夹住原点，内侧净空 opening，中心 Y、Z 为零。参数 depth=8、opening=26；修改后仍须对称且满足开口。',
      defaults:{depth:8,opening:26}, edit:{depth:11,opening:32},
    },
    {
      id:'upright-stop', category:'layout', type:'build',
      prompt:'只放置两个固定实例：居中 40×24×6 板的实例 base 位于原点、方向不变；居中 length×8×4 长方体的实例 upright 绕世界 Y 正转 90°，中心 X=12、Y=0，最低面距板顶 gap，位于板上方。独立参数 length=20、gap=2。',
      defaults:{length:20,gap:2}, edit:{length:31,gap:4},
    },
    {
      id:'lift-crossing', category:'motion', type:'read',
      prompt:'检验移动副 lift 的 travel 从 0 到 30 的 7 个等距位置（含端点），检查 tray 与 bar。返回首个穿透的行程 first、穿透采样点数 count，以及实际验证范围 scope（samples、continuous 或 unchecked）。须有覆盖这些位置和对象对的实测证据。',
      seed:`part foot=box(16,16,2,z0=-5)
part rack=box(10,12,4)
part beam=box(18,4,2)
instance base=place(foot)
instance tray=place(rack)
instance bar=place(beam,at=(0,0,15))
mate fixed=ground(base)
mate locked=ground(bar)
mate lift=prismatic(base,tray,travel=0)`,
      joint:'lift', coordinate:'travel', moving:'tray', obstacle:'bar', step:5, steps:7, first:15, count:1,
    },
    {
      id:'swing-crossing', category:'motion', type:'read',
      prompt:'检验转动副 pivot 的 angle 从 0° 到 120° 的 9 个等距位置（含端点），检查 arm 与 post。返回首个穿透的角度 first、穿透采样点数 count，以及实际验证范围 scope（samples、continuous 或 unchecked）。须有覆盖这些位置和对象对的实测证据。',
      seed:`part disk=cyl(25,2,z0=-5)
part link=box(22,8,4,at=(10,0,0))
part peg=cyl(1,8)
instance base=place(disk)
instance arm=place(link)
instance post=place(peg,at=(0,15,0))
mate fixed=ground(base)
mate locked=ground(post)
mate pivot=revolute(base,arm,angle=0)`,
      joint:'pivot', coordinate:'angle', moving:'arm', obstacle:'post', step:15, steps:9, first:75, count:3,
    },
    {
      id:'quarter-bend', category:'path', type:'build',
      prompt:'只建等圆截面实心弯杆 rod，参数 bend=20 为中心线半径，r=2 为截面半径。中心线是 XY 面内从原点沿 +X 出发、终止于 (bend,bend,0) 沿 +Y 的四分之一圆弧，端面垂直于切线。改参时保持路径与截面关系。',
      defaults:{bend:20,r:2}, edit:{bend:28,r:3},
    },
    {
      id:'square-taper', category:'path', type:'build',
      prompt:'只建实心方锥台 taper，轴为世界 Z，截面边平行 X、Y。正方形从 z=0 边长 24 线性收缩至 z=height 边长 tip，截面中心沿 Z 轴且无扭转。独立参数 height=20、tip=8。',
      defaults:{height:20,tip:8}, edit:{height:32,tip:14},
    },
    {
      id:'blind-floor', category:'change', type:'repair',
      prompt:'只修订 block 的孔深关系。顶面中心的直径 8 盲孔必须保留 floor_t 厚度的底壁，不再固定钻深。保留原参数、底面位置与外形，改厚度和底壁后复查。',
      seed:`param thickness=12
param floor_t=3
part block=box(30,20,thickness,z0=0) | hole(d=8,depth=10)`,
      defaults:{thickness:12,floor_t:3}, edit:{thickness:19,floor_t:4},
    },
    {
      id:'clocked-pattern', category:'change', type:'repair',
      prompt:'将转盘 wheel 的四个直径 4 通孔改为绕 Z 等分的六孔，首孔从 +X 逆时针偏转 phase 度。保持盘的原外形、中心通孔和由 pcd 指定的节圆。保留所有参数及其改参能力。',
      seed:`param pcd=40
param phase=15
part wheel=cyl(35,6) | hole(d=12) | hole(d=4,at=radial(4,r=pcd/2))`,
      defaults:{pcd:40,phase:15}, edit:{pcd:52,phase:27},
    },
  ],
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
