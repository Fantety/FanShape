// Only prompt and two rendered views go to a participant. The rubric, parametric
// references, dimension probes and off-nominal values are for the organizer.
export const cases = {
  module: {
    param:'rise', nominal:6, trial:9, center:[0,0,9], span:86, directions:[[-2,-2,1.4],[0,0,1]],
    prompt:`请按图建这个接线模块。板底中心为原点，上视图右为 +X，上为 +Y。board 60×36×2，4 个直通安装孔 Ø3，中心距 50×26，对称布局。socket 外形 14×12×8，中心 (-23,0,6)，图示矩形插口宽 8 高 4 深 10。pad 10×12，中心投影 (18,0)，板面以上高度参数 rise=6（可调 5–10）。lead 为 Ø2 圆线，两端垂直接在两座顶面中心。方针从左到右命名 p1、p2、p3，边长 2，高 6，沿 X 间距 6，中针投影 (0,-12)。`,
    rubric:['圆角板边及弓形线','座与孔阵列的相对比例','插口类型、开口方向及方针排列','两座、板和线脚分层','边缘过渡、针顶与线弯曲细节'],
  },
  pipe: {
    param:'spacing', nominal:40, trial:48, center:[0,0,18], span:84, directions:[[1,-2,1],[0,-1,-0.5]],
    prompt:`请按图建这个跨障回流组件。基面 z=0，左右两座 inlet、outlet 中心在 X 轴上，关于原点对称，中心距参数 spacing=40（可调 38–50）。两座均为 12×16×12，竖直中心通孔 Ø4。hose 是等截面圆管，外径 8、内径 4，端面与两座上表面同心贴合，中心线最高 z=32，两处弯曲半径均为 8。图中独立的 guard 位于基面中心，14×20×24，与管净距须大于 3。`,
    rubric:['双弯回流外形','跨度、高度与对称性','下开口、管径及竖直接头','跨障空间、座与管的相对位置','弯头过渡、座圆角及挡块上缘'],
  },
  tray: {
    param:'wall', nominal:2, trial:3, center:[0,0,8], span:74, directions:[[1,-2,1.6],[0,-1,0]], cutaway:true,
    prompt:`请按图建这个带承托条的敞口外壳。第二张仅显示 Y≥0 的后半部，以露出支撑。housing 外底中心为原点，外形 48×34×18，四角 R5，侧壁和底厚共用参数 wall=2（可调 1.5–3）。朝 -Y 的壁上有水平居中的矩形通窗，宽 12 高 6，中心 z=10。两根承托条 left、right 各 4×20×2，中心投影 (±14,0)，从内底托起 38×24×9 的居中载荷 load；载荷与壳体本身至少留出 1.5 的间隙。`,
    rubric:['开口轮廓和圆角','开窗居中及内外比例','前窗朝向和贯通','载荷下方架空、承托层次','内外转角和载荷边缘过渡'],
  },
  envelope: {
    param:'span', nominal:70, trial:82, center:[0,0,13], span:96, directions:[[1,-2,1],[0,-1,0]],
    prompt:`只用来检查最大占用空间。请把图中整个提手简化成一个实心长方体 envelope，不要孔、圆角或单独零件。底面中心在原点，总长参数 span=70（X，范围 60–90），宽 30，高 26。`,
  },
};
export const brief = '用 FanShape 建模，单位 mm，Z 向上。交付一份自包含的 .iforge 和简短核验说明。请按题中英文名命名可见对象和可改参数，勿引用外部文件。';
