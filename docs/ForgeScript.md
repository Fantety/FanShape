# ForgeScript v0.4

ForgeScript 是有限、声明式的机械建模语言。它支持受限的纯数学函数和实体模板，但没有循环、脚本执行、任意文件 I/O、Shell、Python 或动态库加载能力。一个 `.iforge` 文件包含 `param`、`let`、`template`、`external`、`part` 声明，可追加 `instance` 和 `mate` 声明；引擎对整个源文件进行确定性求值。

## 独立补丁入口

`.iforge` 与 `eval --code` 始终使用完整源。只有 `eval SOURCE --patch` 接受下列片段，例如对[初始板](../examples/incremental-base.iforge)一次增加参数、派生量、加工和关联盖板：

```text
param margin=12
let span=width-2*margin
extend plate | hole(d=6,at=[(-span/2,0),(span/2,0)],tag=mounts) | chamfer(top_outer,1)
part lid=box(width,depth,3) | move(0,0,20)
```

补丁可新增 `param`、`let`、`template`、`part`。新声明可以前向引用，但不能重名、成环或改变旧引用的绑定。`extend` 后必须是基线中已有的本地 `part` 名称，接一个或多个注册为管道特征的调用。同一目标每批至多一次；新件的操作直接写在声明内。语句以换行或 `;` 分隔。不得修改实例、配合、外部声明或替换、删除、重排已有语句。

补丁按解析字节位置将管道接在原表达式之后、分号或尾注释之前，新增声明放在文件末尾；不重印未编辑区域。`extend` 不是全局保留字，也不作为指令保存。片段与合成源分别受源码字节、词法和嵌套预算限制，合成源还要通过完整建模检查。单行追加不另起一行；多行改动后的诊断按当前源码定位；只有行号变化时，复用原有几何。另存版本和错误恢复见[增量编辑](Agent.md#增量编辑与局部纠错)。

## 坐标和单位

- 长度：毫米；角度：度。
- 右手坐标系，Z 轴向上。
- 基础实体默认以原点居中；`at=(x,y,z)` 移动到指定位置，`z0=value` 将底面放到指定 Z。
- 角度数学函数 `sin/cos/tan` 接受度并返回普通数值。

## 声明和表达式

```text
param width = 120       # 可由 Agent 通过 set 修改
let half = width / 2     # 派生值
part block = box(width, 40, 10)
```

表达式支持数字、命名引用、列表、调用、`+ - * / ^`、括号以及 `sqrt`、`sin`、`cos`、`tan`、`abs`、`min`、`max`、`pi`。前向引用允许，但循环依赖和未定义引用会返回 `E_DEPENDENCY`。

`param` 必须是有限数值；`let` 可声明纯函数，也可为数值、点集、位置模式、轮廓或几何表达式；`part` 的结果必须是一个有效、封闭、正体积实体。

## 实体模板与显式数值表

`let shape=...` 复用一个已绑定的几何表达式，`let f(x)=...` 是纯数学函数。需要用不同数值构造实体时，单独声明 `template`：

```text
param web=4
template rib(x,h,a)=box(8,web,h) | rotate(axis=z,angle=a) | move(x,0,0)
let stations=[(0,10,0),(5,14,8),(10,12,-5)]
part bracket=fuse_rows(rib,stations)
template bar(a,b,r)=sweep(circle(r),path([a,b]))
part brace=bar((0,0,0),(90,0,15),4)
```

- 模板有 1–12 个不重名的局部形参，调用用位置实参，每项是有限数值、数值二元组或三元组。形参遮蔽同名数值；`axis=z` 等符号槽仍按注册表解释，不是动态名称。模板是实体表达式，不是管道步骤。可直接用作 `part` 或 `add`、`cut` 的工具。
- 模板从已注册的实体构造开始，可接特征管道，允许算术、数值引用、纯函数、轮廓、路径、选择器和位置模式等。不接受外部实体、字符串、装配、嵌套模板、递归或求解后的位姿。调用时绑定参数并展开为普通建模操作，沿用原有精确几何、预算、缓存和失败回滚。一次编译最多访问 65,536 个模板展开表达式节点，另受原有深度及操作数限制。`dependencies` 保留到模板、数值表及捕获量的依赖；`source` 可读取模板声明。
- `fuse_rows(shape,rows)` 的 `shape` 是模板名，`rows` 是 1–64 个显式参数列表。第一行给出初始实体，其余行按原顺序逐次 `add`，不会重新排列或跳过失败行。单参数行可写 `[r]`。每一步都必须满足原有实体与布尔要求；错误注明可定位的调用位置和从 1 起的行序号。表驱动的是**单个连通实体**，不生成独立件、装配身份或隐式循环。相同定义的独立副本用 `place_array`，不同活动构件分别声明并装配。

见[双侧闭环机构](../skills/fanshape/assets/studies/paired-linkage.iforge)和[位姿测量](Agent.md#机构测量与比例联动)。

## 函数曲线与曲面

优先使用能准确描述设计的解析图元（例如 `ellipse`、`torus`）。轮廓、路径或外形由连续方程控制时，**传函数名和参数区间**，不必列出采样点。完整示例见[弹簧与异形支座](../examples/function-spring.iforge)。

```text
param radius=6
let r(t)=radius+0.8*cos(5*t)
let foot(t)=(2*r(t)*cos(t),2*r(t)*sin(t))
let wind(t)=(9*cos(t),9*sin(t),2+t/60)
let wall(u,v)=(r(u+30*v)*cos(u),r(u+30*v)*sin(u),16*v)
let route=path(wind,t=(0,720))
part cam=extrude(profile(foot,t=(0,360)),3,z0=-3) | hole(d=4)
part coil=sweep(circle(0.8),route)
part post=surface(wall,u=(0,360),v=(0,1),cap=true)
```

- `let f(t)=...` 或 `let f(u,v)=...`：一个或两个互异数值形参，局部名字遮蔽外部同名变量。函数体使用普通算术、已有数学函数、数值声明和其他纯函数；返回一个数、二元组或三元组。调用只传位置参数，如 `r(45)`、`foot(90)`。允许前向引用；禁止递归、重定义内置操作、几何调用、管道及脚本。独立补丁可新增函数，`set` 修改捕获的参数。
- `profile(f,t=(a,b),tol=0.01)`：二维函数生成局部 XY 样条轮廓，首尾不同就补直线。可直接用于 `extrude`、`revolve`、`pocket`、`section`、`station` 和 `sweep`。例如 `let arch(t)=(t,4-t^2)` 配合 `profile(arch,t=(-2,2))`。变截面需要兼容边序、起点与方向，函数段在共同节点上对应。
- `path(f,t=(a,b),closed=false,tol=0.01)`：二维函数补 Z=0，三维函数直接生成空间路径。`t` 请使用命名参数，第二位置参数仍为 `closed`。不补线；闭合时必须回到起点且同向相切。主路径和 `guide` 都可使用函数。扫掠按拟合曲线的弧长分配站点、导轨进度和扭转，不按参数值等分。残余转角报错给出修正后的 `twist` **总角度**。
- `surface(f,u=(a,b),v=(c,d),cap=false,thickness=...,tol=0.01,at=...,z0=...)`：二元函数返回三维坐标。默认曲面本身必须闭合，如[双周期起伏环](../examples/function-ring.iforge)或单向周期、另一个方向两端收束为极点的球形面。`cap=true` 才补平面端面；不可用它封闭非平面裂口。另一种选择是[开放面加厚](../examples/function-saddle.iforge)：`thickness` 非零，沿有向参数域的 `∂S/∂u × ∂S/∂v` 单侧法向偏置，负值反向，保留原面。不得同时要求封端和加厚。输出为单个闭合实体，可继续布尔、变换和加工。

各区间两端须为不同的有限数，按书写顺序遍历。曲线和曲面分别用三次和双三次 B 样条表示。`tol` 是正的毫米位置拟合目标，不改变拓扑容差；点列形式不接收 `t` 或 `tol`。`validation.<零件>.fits` 给出 `function`、`kind`、`tol`、`max_sample_error`、`samples`、`intervals`、`periodic`、`closed`。`closed` 描述拟合输入是否自然闭合，而非加厚、封端或补直线后的实体状态。独立抽检不是连续域数学证明，也不保证曲率误差、偏置精度或加工公差。需要更高精度时减小 `tol` 并复测。

函数调用链最多 32 层，展开后每个函数最多 4096 个寄存器。每条曲线最多 4096 个区间；曲面每方向最多 512 个区间、总计最多 65536 格。另有求值、几何和扫掠面片预算，达到任一上限即拒绝，不降级到网格。遇到错误先检查参数位置、重复绕行、退化、接缝、开口和偏置方向；预算不足时缩短参数域、降低频率或显式放宽 `tol`。

## 锁定外部定义

`external 名称 = asset(路径, 选择器, sha256=摘要)` 声明共享只读定义。路径和摘要使用 UTF-8 双引号字符串，转义同 JSON；例如 `"../零件 A/座.step"`、`"D:\\CAD\\座.stp"`。以下是语法模板，摘要占位符需替换为文件实际字节的 64 位十六进制 SHA-256。用 `inspect` 的 `reference` 查询复制已验证成员的 `forge_script`，或运行[可直接构建的双单元示例](../examples/paired-units.iforge)。

```text
external insert = asset("assets/insert.step",member=2,sha256="<64 hex>")
external jaw = asset("../clamp/main.iforge",part="jaw",sha256="<64 hex>")
external unit = asset("../unit/main.iforge",assembly=true,sha256="<64 hex>")
```

- 文件身份必须是字面量，不允许用参数计算路径、选择器或摘要。三种选择器互斥。STEP/STP/BREP `member` 是 `reference` 从 1 起的**出现序号**，不是严格读取的实体编号。成员已包含文件累计变换；单成员深检通过不代表整文件通过。`.iforge` 的 `part` 按定义名取局部实体，沿用子项目参数。`assembly=true` 可用于两类来源，要求整组可用，不删除错误成员。
- 相对路径逐层以声明文件目录为准；内联源码和标准输入用 `--base-dir` 或调用目录。允许绝对、上级及系统可访问的共享路径。每次调用重新核对依赖的实际字节；[迁移或更新依赖](Agent.md#持久化外部模型)用显式操作。
- `external` 永不自动可见。可以只摆放外部实例，也可只将外部单实体用作 `datum_plane`、`datum_axis` 和草图 `project_edge` 的精确来源。不得赋给 `part`、进入造型管道或做布尔操作数；别名也不会解除只读限制。不从测量结果隐式生成数值参数。
- 对刚性组用 `datum_axis(unit,faces(axis=z),child="post")` 等按叶定义空间重选，再变换到组局部。`datum_child(unit,"mount")` 读取子项目命名接口；子项目中按零件定义声明的接口要用 `"实例/基准"` 区分出现。父级只约束整组，不驱动内部运动副。重复放置时叶路径如 `left_unit/post`，叶位姿是父级世界位姿与子局部位姿的乘积。

## 实例与静态配合

没有 `instance` 时，每个 `part` 仍是场景中的一个零件。声明任意 `instance` 后，**所有 `part` 都只作定义**；未实例化的定义也须通过实体校验，但不参加场景查询或导出。所有声明共用名称空间。`place` 的第一个参数按定义名绑定；配合的 `a`、`b` 按不同的实例名绑定。它们支持前向引用。实例不能作为布尔运算的实体输入。

```text
param gap = 1
part ring = cyl(8,4) | hole(d=6)
instance lower = place(ring)
instance upper = place(ring,at=(2,0,9))
mate fixed = ground(lower)
mate center = mate_axis(lower,upper,z,z)
mate seat = mate_plane(lower,upper,z,(0,0,-1),(0,0,2),(0,0,-2),offset=gap)
```

上环中心解为 `(0,0,4+gap)`，仍可绕同轴线旋转。改变 `gap` 不重建 `ring`。更多参见[双销定位夹具](../examples/fixture.iforge)。

`place(part,at=(0,0,0),axis=z,angle=0)` 先绕穿过定义原点的轴作右手旋转，再平移；也可单独传 `frame=datum(origin,u,v)`。`frame` 与 `at/axis/angle` 互斥。这是刚体位姿，不支持缩放或反射；需要镜像时在定义内使用 `mirror`。未固定的位姿是求解初值，不是硬约束。

**独立实例阵列。** `instance 根名=place_array(定义,positions,frame?,fixed?)` 可用于本地零件、外部零件或刚性子装配。它复用定义的精确几何，生成独立刚体，不做布尔合并。见[万件装配](../examples/large-assembly.iforge)。

```text
part pin=cyl(2,8)
instance pins=place_array(pin,positions=grid(100,100,990,990),fixed=true)
instance spares=place_array(pin,linear(3,(8,0,0)),frame=datum((0,550,0)))
mate anchor=ground(spares_1)
```

- `positions` 可为非空二维或三维点列表、从原点起的 `linear(n,step)`、居中的 `grid(nx,ny,dx,dy)` 或 `radial(n,r,angle=0)`。网格用首末中心的**总跨度**，不是间距；单点轴取 0。圆周只改变位置，不转动各件。所有偏移在可选的共同 `frame` 下变换，默认世界系。计数为正整数，同一阵列不能有重合位置。
- 一维和显式列表命名为 `spares_1` 等，网格为 `pins_1_1` 等（列、行均从 1 起）。参数变化时保留仍存在的索引。允许前向引用成员；名称冲突或缩小后仍引用已删除成员会使整个事务失败。根名用于选取整组，如 `--selection pins`，不是配合端点；子装配叶路径以生成的成员名开头。
- 默认 `fixed=false`，位姿是初值，每件可独立参与配合；`fixed=true` 固定各件的初始位姿，不需要逐件写 `ground`。加工刀具阵列的单件建模预算与装配实例数量无关。

下表的 `pa,pb` 是两定义坐标中的点，省略时均为 `(0,0,0)`；`da,db` 是对应局部方向，可写 `x/y/z` 或非零三元组。配合时转换到世界坐标并归一化方向；下文 A、B 分别是变换后的 `pa,pb`。尺寸应与零件定义引用相同的参数或 `let`，不绑定临时面号。可选字段用 `?` 标记。

| `mate 名称 =` 后的调用 | 约束 | 独立时限制的自由度 |
|---|---|---:|
| `ground(a)` | 固定在声明的位姿 | 6 |
| `mate_point(a,b,pa?,pb?)` | A 与 B 重合 | 3 |
| `mate_plane(a,b,da,db,pa?,pb?,offset?,flip?)` | 默认法向相反，`flip=true` 时同向；沿 A 法向的有符号偏距默认 0 | 3 |
| `mate_axis(a,b,da,db,pa?,pb?,flip?)` | 过 A、B 的有向轴共线，默认同向，`flip=true` 时反向 | 4 |
| `mate_parallel(a,b,da,db,flip?)` | 只对齐方向，默认同向，`flip=true` 时反向 | 2 |
| `mate_angle(a,b,da,db,value)` | 两方向夹角 0° 至 180°，不指定转动分支 | 1；端点为 2 |
| `mate_offset(a,b,da,value,pa?,pb?)` | `B−A` 在 A 方向的有符号投影为 `value` mm，不约束平行 | 1 |
| `mate_distance(a,b,value,pa?,pb?)` | 两点欧氏距离，非负，0 按点重合求解；不是两实体的最小间隙 | 1；0 时为 3 |
| `mate_frame(a,b,fa,fb)` | 整个局部坐标系对齐，原点和三个方向都重合 | 6 |

上表所有 `mate_*` 都允许成对传 `fa`、`fb` 局部基准，代替**全部** `pa/pb/da/db`，基准原点是局部点，Z 轴是方向。`mate_frame` 必须用基准。例：`mate seat=mate_plane(lower,upper,fa=top,fb=bottom,offset=gap)`；`mate pitch=mate_angle(lower,upper,fa=left,fb=right,value=30)`。偏距有符号，点距无符号。求解后仍需另查实体净距。

装配按连通分量求解，大分量使用稀疏雅可比。顶层实例数、叶片数、配合数和分量刚体数不再设固定件数上限，受[资源预算](Agent.md#装配规模与资源预算)、格式范围和实际几何复杂度约束。无固定件的分量暂以字典序第一个实例为数值参考，诊断仍计入整体 6 个自由度。欠约束可提交，位姿不保证唯一。相同源码从相同初值重放，不把求解结果写回参数。局部数值求解不保证找到全部解或保持运动分支。请另行用 `interference` 验证指定实例对，配合成功不代表无干涉。几何导出只包含求解后的实例；只有 `.iforge` 保留定义和配合语义。

## 命名基准、局部偏置与接口对齐

`let` 可保存和复用以下五种基准表达式，随参数重建并保存在 `.iforge` 中，不保存临时面号：

| 调用 | 含义 |
|---|---|
| `datum(origin,u?,v?,space?,owner?)` | 原点和正交的局部 X/Y 轴；`u`、`v` 用轴名或三元向量（`u=y,v=z` 等价于 `u=(0,1,0),v=(0,0,1)`）；缺省轴为标准 X/Y，Z 为 `u × v` |
| `datum_relative(base,offset?,axis?,angle?)` | 相对基准；`offset=(0,0,0)`、`axis=z`、`angle=0` 为缺省值 |
| `datum_align(local,target)` | 求取将 `local` 接口完整对齐到 `target` 的刚体放置基准 |
| `datum_plane(part,selector,u?)` | 定义空间中的唯一平面，原点取面积质心，Z 为有向外法向 |
| `datum_axis(part,selector,u?)` | 定义空间中的唯一解析圆柱面，原点取真实轴上点，Z 沿轴向 |

- **方向与位置**：`datum`、`sketch`、`section` 的 `u/v`、`datum_plane`/`datum_axis` 的 `u`、`sweep.xdir`、相对旋转和放置轴、配合方向、面筛选方向均接受 `x/y/z` 或非零数字三元组。方向槽中的裸轴名是常量，即使存在同名参数；为兼容旧源，原先按列表解析的 `datum/sketch/section` 的 `u/v` 和 `sweep.xdir` 若遇到同名 `let` 向量（含别名）仍使用该向量。新建自定义方向请用其它名字。负方向用 `(0,0,-1)` 等向量。`sweep.xdir` 还兼容二元组（Z=0）。原点、偏移量、端点坐标不能写成轴名。`mirror`、`align` 等仅沿主轴工作的操作仍只接受轴名。
- **局部语义**：`datum_relative` 的偏置和转轴均用 **base 自身的 XYZ** 表达。围绕 base 原点按右手角度旋转子坐标轴，再沿 base 的轴平移；不是沿旋转后的子轴平移，也不是绕世界原点公转。`axis` 支持 `x/y/z` 或非零三元组。毫米、度、右手系、Z 向上约定不变。
- **完整对齐**：`datum_align` 的结果满足 `placement × local = target`，三条轴**同向**。它不是自动反向的面配合；面对面接口需要显式旋转目标，例如 `datum_relative(target,axis=x,angle=180)`。仅做刚体变换，不缩放或镜像。
- **基准空间**：可声明 `space=world`、`space=part,owner=pin`、`space=instance,owner=pin_a`。省略为 `consumer_defined`。局部所有者必须是相应类型的真实声明，可前向引用，不形成几何依赖。`datum_relative` 继承空间，`datum_align` 保存 `mapping_from` 与目标空间。`place(...,frame=f)` 将 f 当作定义到世界的位姿；草图/截面将其当作定义中的坐标系；运动副 `fa/fb` 将其当作各自零件定义中的局部坐标系。空间或所有者错配、未标注、混用及未固定的对齐初值在 `datum_warnings` 提示，保留原数值，不自动转换，不阻止提交。
- **不是动态约束**：`datum_align` 只计算声明的放置/求解初值，不会自动跟踪另一个实例求解后的移动。动态联系仍使用 `mate` 和运动副；固定声明位姿需显式 `ground`。
- **验证与检查**：所有命名基准（即使尚未使用）都在事务内验证；输入及组合后的原点必须有限且每分量在 ±10⁹ mm 内。每次解析最多 128 层调用、4096 个不同调用节点，超限报 `E_BUDGET`，共享表达式不会指数展开。前向引用允许、循环报 `E_DEPENDENCY`；失败不提交部分基准或几何。
- `inspect SOURCE --query '{"kind":"scene"}'` 的 `source_datums.entries` 按源 `let` 名返回解析后的 `frame`、`operation`、`source_line`（构造表达式所在行；别名仍指向原构造）。逐项读取 `space/owner`，不自动换算为世界基准。`part` 聚焦仅过滤场景对象，不过滤这些源基准。`scene` 的世界候选不能直接作为定义空间规则；使用下述 `interfaces` 查询。

```text
param reach = 12
param pin_length = 8
let pin_base = sketch([pt(center,0,0)],[scircle(rim,center,2)],
    [fix(center,0,0),radius(rim,2)])
part pin = extrude(pin_base,pin_length)
let carrier = datum((30,20,10),u=y,v=(-1,0,0),space=world)
let target = datum_relative(carrier,offset=(reach,0,0),axis=y,angle=90)
let pin_tip = datum((0,0,pin_length),space=part,owner=pin)
let placement = datum_align(pin_tip,target)
instance mounted = place(pin,frame=placement)
mate fixed = ground(mounted)
```

拉伸从草图所在的局部 Z=0 开始，销顶和拉伸高度共用 `pin_length`。若改用默认居中的 `cyl`，顶面在半高处；要保持同一基准可指定 `z0=0`。对齐后销顶位于 `target` 的原点 `(30,20+reach,10)`，无需手算销的世界位姿。草图、截面与运动副需要局部基准，请勿直接使用这个世界目标。完整可运行示例见 [relative_datums.iforge](../examples/relative_datums.iforge)。

### 持久几何接口：保存选择规则，不保存面号

```text
param height = 20
param bore_d = 10
part housing = box(80,60,height) | hole(d=bore_d)
let mounting = datum_plane(housing,faces(type=plane,normal=z),u=x)
let bore = datum_axis(housing,faces(type=cylinder,axis=z,radius=bore_d/2))
let fixture = datum((30,15,60),space=world)
instance installed = place(housing,frame=datum_align(mounting,fixture))
mate fixed = ground(installed)
```

- `part` 必须直接指向活动设计中的 `part` 或 `external` 声明；可前向引用，不能传实例、裸文件路径或临时实体。结果自动带 `space=part` 和该定义的 `owner`。`faces(...)` 中的方向、面积、半径与质心 `x/y/z` 都针对**定义**的精确 B-Rep，不是某个实例的求解后位置。`normal` 有方向；`axis` 匹配平行轴，选中后按给定方向决定正负，未给定时使用规范方向。圆柱的轴上点不保证在端面、孔口或圆柱中点，平面质心也可能落在孔内。
- `u` 为非零且垂直于 Z 的 `x/y/z` 或三元组，确定绕轴的零角方向；省略时生成确定性的正交基，不代表装配意图。需要明确角向的接口应显式指定。派生、对齐和消费方式与普通命名基准相同。只标注所有者不读取几何；用接口驱动自身上游几何形成环时报 `E_DEPENDENCY` 并给出路径。
- 接口必须唯一匹配，即使 `faces(...,unique=false)` 也不选首项。零匹配或多匹配报 `E_SELECTION`，返回条件、数量及最多 8 条区别证据；内核故障不是零匹配。失败保留最后一次成功修订。重建按依赖顺序重选，解析位姿变化会使下游旧几何缓存失效。每事务同一定义只加载一次接口拓扑，绑定选择器总计最多访问 1,048,576 个面次。
- `.iforge` 只保存源规则。当前唯一不等于跨修订同一张面。用 `inspect` 的 `interfaces` 查询发现定义空间规则，用 `datums` 检查 `binding` 和指定实例的世界投影。见 [bound_interfaces.iforge](../examples/bound_interfaces.iforge)。

## 运动副与限位

运动副也是 `mate`。`fa`、`fb` 分别是实例 a、b 的**局部** `datum(origin,u,v)`，省略各自默认为原点和标准 XYZ 轴。两基准重合即所有坐标的零位。位移沿 A 的基准轴，转角按右手定则；例如 `fa` 的 Z 指向实例的 X 时，`travel` 沿实例的 X，不是世界 Z。零位除了轴向还由局部 X 确定。

| 调用（`?` 表示可省略） | B 相对 A 允许的运动 | 不驱动时自由度 |
|---|---|---:|
| `revolute(a,b,fa?,fb?,angle?,angle_limit?)` | 原点重合、Z 同向，绕 Z 旋转 | 1 |
| `prismatic(a,b,fa?,fb?,travel?,travel_limit?)` | 三轴同向，只沿 Z 平移 | 1 |
| `cylindrical(a,b,fa?,fb?,angle?,travel?,angle_limit?,travel_limit?)` | 绕 Z 旋转、沿 Z 平移，两者独立 | 2 |
| `spherical(a,b,fa?,fb?,roll?,pitch?,yaw?,roll_limit?,pitch_limit?,yaw_limit?)` | 原点重合，方向矩阵为 `Rz(yaw) Ry(pitch) Rx(roll)` | 3 |
| `planar(a,b,fa?,fb?,x?,y?,angle?,x_limit?,y_limit?,angle_limit?)` | Z 同向，沿 A 的 X、Y 平移并绕 Z 旋转 | 3 |

```text
param stroke = 12
part block = box(8,8,8)
instance fixed = place(block)
instance slide = place(block)
mate anchor = ground(fixed)
let along_x = datum((0,0,0),(0,1,0),(0,0,1))
mate guide = prismatic(fixed,slide,fa=along_x,fb=along_x,travel=stroke,travel_limit=[8,40])
```

- 坐标给数值或参数表达式即增加一条驱动方程，不给则由初值及其他配合决定。任一坐标可独立指定闭区间 `坐标名_limit=[下限,上限]`，下限须小于上限。固定值直接指定坐标。限位不作为等式扣减自由度；被动坐标可用最近边界作为初值。显式目标或求解结果越界报 `E_JOINT_LIMIT`，不静默截断目标，也不保证找到其他可行分支。
- `x,y,travel` 用 mm（绝对值至多 10⁹），其余用度（绝对值至多 10⁶）。球面副 `pitch` 的驱动值、限位不得超出 ±89.999°。极点附近自由球面副标 `singular=true`，不把欧拉角当成唯一表示；带驱动或限位时须换基准。旋转位姿本身不含圈数，按显式目标、否则限位中点、否则零附近的等价角测量。驱动 360° 与 0° 的终态方向相同，限位判断及采样路径不同。
- `inspect` 的 `assembly` 在 `mates.名称.joint` 返回局部基准和 `coordinates` 下各坐标的实测值、单位、驱动目标及限位。改参用 `eval SOURCE --set`；[只读运动采样](Agent.md#只读运动采样)使用 `inspect`，不生成新修订。参见[分度摆臂](../examples/indexing-lever.iforge)、[直线滑台](../examples/linear-stage.iforge)。

## 管道

几何特征通过 `|` 接在前一个实体后：

```text
part plate = box(100, 60, 10)
  | fillet(vertical, 4)
  | hole(d=6.5, depth=through, at=grid(2, 2, 76, 36))
```

`add`、`cut`、`intersect`、`move`、`rotate`、`mirror`、`align`、`hole`、`slot`、`pocket`、`lighten`、`shell`、`fillet`、`chamfer` 是管道特征。基础实体和 `extrude`、`revolve`、`sweep`、`loft` 可以作为管道输入或独立表达式。

## 基础实体和轮廓

注册表的可执行签名由 `fanshape-lang` 生成；运行 `fanshape spec --topic core` 可查看操作参数顺序。`?` 表示可选参数，`|` 前缀表示管道操作。

- `box(w,l,h, at=..., z0=...)`
- `cyl(r=...|d=..., h=..., at=..., z0=...)`
- `cone(r1,r2,h,...)`、`sphere(r,...)`、`torus(r,tube,...)`、`pipe(ro,ri,h,...)`
- `circle(r=...|d=...)`、`ellipse(major,minor,angle=0)`、`rect(w,l)`、`wrap(disks,offset=0,wall=...)`、`polygon(points)`、`profile(points)`
- `extrude(profile,h,axis=z,z0=...,at=...)`
- `revolve(profile,angle=360,axis=z,at=...)`

`wrap` 用一组局部 XY 圆盘的**公外切线和圆弧**生成闭合轮廓，可用于异径轮带、连接板、法兰、密封环和中空罩壳。`disks` 是沿外轮廓顺时针或逆时针排列的 2..64 个 `(x,y,半径)`，不重复首项。每个圆必须有非退化的包角，每条切线必须支承所有圆。错序、内含、被遮蔽、三圆共切于同一边或低于几何容差时拒绝，不会悄悄跳过中间轮。允许相交的构造圆（例如圆头支架），不代表物理滚轮可以相交。

`offset` 是加到**所有半径**的有符号距离，原半径和调整后的半径都必须为正。不写 `wall` 时填满轮廓；给出正的 `wall` 时，以调整后的轮廓为**内边界**，沿法向向外等厚扩展，形成一个带孔轮廓。只构造几何，不计算预紧力、节径、摩擦或绕入式张紧路径。交叉或内切路线请显式构造 `profile`。

```text
param span=72
let pads=[(0,0,12),(span,0,23)]
part belt=extrude(wrap(pads,wall=3),14)
part guard=extrude(wrap(pads,offset=7,wall=2),20,z0=-3)
part plate=extrude(wrap(pads,offset=9),4,z0=-7) | hole(d=8,at=[(0,0),(span,0)])
```

`ellipse(15,6,30)` 以局部原点为中心，长、短**半轴**分别为 15 和 6 mm，长轴从局部 +X 逆时针旋转 30°。可用于拉伸、截面或型腔，不是 `path` 路径段。

轮廓点可以是 `(x,y)` 或 `(x,y,z)`。`line(end)` 和 `arc(mid,end)` 作为 `profile`/`polygon` 的后续段。首尾不同的轮廓自动以直线封闭；自交轮廓会被精确内核拒绝。

## 约束草图

用 `let` 为草图命名，方便先检查再建模。除 `rigid` 显式保留的组内形状外，坐标初值只帮助迭代选取解，尺寸由约束驱动。示例中的圆心从 `(1,1)` 移至原点，半径从 4 mm 求解为 5 mm。

```text
param r = 5
let disk = sketch([pt(o,1,1)], [scircle(rim,o,4)],
                  [fix(o,0,0),radius(rim,r)])
part boss = extrude(disk,10)
```

[约束支架](../examples/sketch-bracket.iforge)演示共享端点、有向尺寸和只读参考尺寸。[圆弧长圆槽](../examples/sketch-slot.iforge)演示圆弧方向、构造线及相切。`fanshape spec --topic sketches` 列出可执行签名。

### 图元和尺寸

`sketch(points,geometry,constraints=[],origin=...,u=...,v=...,frame=...,references=[])` 的前三项是列表。点名和曲线名在本草图中共用一个独立命名空间，按字面标识符引用。初值、尺寸和坐标可使用参数表达式。方向采用度。

| 写法 | 语义 |
| --- | --- |
| `pt(id,x,y)` | 二维点坐标的初值，每个点有两个未知量 |
| `segment(id,a,b)` | 从点 a 到点 b 的有向线段 |
| `scircle(id,center,initial)` | 整圆，圆心由点名引用，半径有一个未知量，初值须为正 |
| `sarc(id,a,b,center,clockwise=false)` | 从 a 到 b 的圆弧，默认逆时针。自动约束两端到圆心的距离相等 |
| `sellipse(id,center,axis,initial)` | 整椭圆。`center`、`axis` 均为点名，中心到长轴端点的向量确定长半轴长度和方向，`initial` 是短半轴正初值 |
| `selliptic_arc(id,a,b,center,axis,initial,clockwise=false)` | 椭圆弧。端点 a、b 自动约束到支撑椭圆，默认从 a 逆时针走到 b，可跨零或走大弧 |
| `major_radius(id,value)`、`minor_radius(id,value)` | 驱动椭圆或椭圆弧的长、短半轴，单位 mm |
| `equal_axes(a,b)` | 约束两个半轴分别相等，不约束中心和方向。圆及圆弧的两个半轴都取半径 |
| `fix(a,x,y)`、`coincident(a,b)` | 固定坐标、两点重合，各有两个标量方程 |
| `horizontal(a,b)`、`vertical(a,b)` | 两点的 y、x 分别相等 |
| `dx(a,b,value)`、`dy(a,b,value)` | 从 a 到 b 的带符号坐标差 |
| `distance(a,b,value)`、`direction(a,b,angle)` | 正距离和从局部 +X 轴逆时针量起的有向角 |
| `radius(id,value)`、`diameter(id,value)` | 驱动圆或圆弧的正半径或正直径 |
| `arc_length(id,value)` | 仅用于 `sarc`。按从 a 到 b 的指定方向驱动正弧长（mm），不取最短弧，也不折算整圈 |
| `rigid([a,b,curve,...])` | 保持成员初始形状及相对位置，可整体平移和旋转，不允许翻转或缩放 |
| `parallel(a,b)`、`perpendicular(a,b)` | 两线段平行或垂直，反向也成立，角残差以 180° 为周期 |
| `angle(a,b,value)` | 第一条有向线段转至第二条的逆时针角，周期 360° |
| `collinear(a,b)`、`equal_length(a,b)` | 两条线段的支撑直线重合、两条线段等长 |
| `concentric(a,b)`、`equal_radius(a,b)` | 同心可混用圆、椭圆及其弧；等半径仅限圆与圆弧 |
| `midpoint(a,id)`、`on_curve(a,id)` | 点 a 位于线段中点，或位于线段、圆、椭圆及其弧上。落在延长线或补弧上会被拒绝 |
| `signed_distance(a,id,value)` | 点 a 到有向线段支撑直线的垂距，左正右负 |
| `symmetric(a,b,axis)` | 两点关于局部线段 axis 的支撑直线对称，可用构造线做轴 |
| `tangent(a,b,side=left)` | 线段与圆、椭圆或其弧相切，中心在线段前进方向的左侧或右侧 `right` |
| `tangent(a,b,internal=false)` | 两个圆或圆弧默认外切。内切时第一个圆包围第二个圆 |
| `reference(a,b)` | 只读距离，在检查报告中返回，不参与求解 |

以上曲线均可用 `construction=true` 参与约束并排除在轮廓之外。相切检查要求切点落在实际线段或裁剪弧范围内。多个离散解可能都满足约束，优先用 `dx`、`dy`、`direction`、`clockwise` 和相切分支表达意图。距离、方向和圆弧半径涉及的两点初值应互异。

### 椭圆与椭圆弧

```text
let s = sketch([pt(o,0,0),pt(a,10,0),pt(b,0,5)],
  [selliptic_arc(rim,a,b,o,a,4),segment(chord,b,a)],
  [fix(o,0,0),fix(a,10,0),vertical(o,b),minor_radius(rim,5)])
part segment_plate = extrude(s,3)
```

这里 a 同时是长轴端点和起点。b 的初值选择上半支。改成 `clockwise=true` 后，轮廓从 90° 的弓形变为 270° 的弓形。一般情况下 `start_param_deg`、`sweep_param_deg` 是偏近点角及其正扫幅，不是极角或弧长；用 `clockwise` 判断方向。在椭圆自身坐标系内，点为 `(major*cos(t),minor*sin(t))`。`angle_deg` 则是长轴方向角。

长半轴不得小于短半轴，两者都须大于退化公差；中心与长轴端点初值不得重合。整圈用 `sellipse`，不要给弧重复端点。可组合直线、圆弧和椭圆弧，不能用 `arc_length` 驱动椭圆弧或对两条椭圆使用 `tangent`。见[半椭圆耳板](../examples/elliptic-lug.iforge)。

### 弧长与刚性组

[扇形板示例](../examples/sketch-sector.iforge)把一个孔与起始径向边编为刚性组，终止边由外缘弧长确定：

```text
param r = 24
param travel = 48
param bearing = 15
let outline = sketch(
  [pt(o,0,0),pt(a,r,0),pt(b,0,r),pt(h,r/2,r/5)],
  [segment(arm,o,a),sarc(rim,a,b,o),segment(stop,b,o),scircle(bore,h,2)],
  [rigid([arm,bore]),fix(o,0,0),direction(o,a,bearing),arc_length(rim,travel)])
part sector = extrude(outline,5)
```

- `arc_length` 的目标是 `r × θ`，θ 为正扫角（弧度），从局部 +Z 看默认逆时针，`clockwise=true` 则顺时针。比如从 +X 到 +Y 的半径 10 mm 圆弧，两种方向的弧长分别为 `5*pi` 和 `15*pi`。起点、终点和圆心初值应互异；整圆用 `scircle`。半径未定时也可用弧长与扫角反求半径。
- `rigid(members=[...])` 接受非空的局部标识符列表，可混用点、线段、圆弧、整圆、椭圆、椭圆弧和构造几何。线段带入两端点，圆弧带入两端点与圆心，整圆带入圆心和初始半径。椭圆带入中心、长轴端点和短半轴，椭圆弧还带入首尾点。只列圆心不会锁住圆半径。显式成员不能重名，共用的点只计算一次。展开后至少需要两个位置不同的点；仅有一个整圆时请直接用 `radius`。
- 每次构建都从本次参数求值后的初始形状确定组内尺寸，不沿用上一次解。若把圆弧整体编入组，其初始两端必须等半径，不能再用不同的弧长改变形状。示例只把 `arm` 和 `bore` 编入组，所以 `travel` 仍可调。各组共享一个点时，仍可绕该点相对旋转。
- 独立自由组有 3 个自由度。`fix` 一个成员点后剩 1 个，再用两点 `direction` 定向。含 N 个不同点 ID 和 M 个独立半径变量（整圆、椭圆及椭圆弧各一个）的组生成 `2*N-3+M` 个标量方程，计入草图预算。组外的辅助点和构造几何仍需约束。

### 只读投影与增量求解

把参考放在 `references` 列表里，在本地几何和约束中直接使用生成的名字。下面的轴套跟随轴的实际顶圆，`r` 改变时内孔一起变化；`shaft` 是设计内的实体，不是外部文件路径。

```text
param r = 6
part shaft = cyl(r,20,z0=0)
let s = sketch([pt(o,0,0)], [scircle(outer,o,10),scircle(inner,o,5)],
  [concentric(inner,rim),equal_radius(inner,rim),radius(outer,10)],
  origin=(0,0,22), references=[project_edge(rim,shaft,edges(type=circle,z=20))])
part collar = extrude(s,5)
```

| 操作 | 生成的只读几何 |
|---|---|
| `project(id,source,member)` | 上游草图中的一个点、线段、圆、椭圆或其弧（包括构造几何）。点直接命名为 `id`；曲线名为 `id`，端点名为 `id_a`、`id_b`，中心名为 `id_center`，椭圆长轴端点为 `id_axis`（按类型提供）。 |
| `project_boundary(id,source,member)` | `member` 所在的一条闭环，不包含其他环。保留共享点，全部点名和曲线名变为 `id_原名`，如 `project_boundary(ref,s,rim)` 产生 `ref_rim`。 |
| `project_edge(id,source,selector)` | 上游实体定义或表达式中唯一匹配的直线、圆、椭圆或裁剪弧边。端点、轴端点和中心按 `project` 规则命名；直线端点按投影后的 X、再按 Y 排序。支持 `edges(...,from=标签)`，始终要求唯一，拒绝接缝和退化边。弧按底层参数递增顺序定义端点，不按相邻面行走方向定义。 |

- 从源坐标系到世界，再正交投影到目标草图的局部 XY。省略坐标系按世界 XY 解释。装配中使用**定义**的坐标，不跟随某个实例位姿。圆与圆弧在平行平面仍是圆与圆弧；斜投影成为椭圆与椭圆弧，半轴为 `r` 和 `r*abs(cos(倾角))`。源椭圆斜投影时重新求主轴，整环投影保留原点名，新增 `前缀_曲线名_axis` 标识新长轴端点。法向点积为负时翻转弧方向。压成直线的曲线、闭环及投影成点的线段会被拒绝。
- [斜环孔板](../examples/elliptic-aperture.iforge)用 `concentric(window,ref)`、`equal_axes(window,ref)` 跟随投影尺寸，用 `direction(p,q,0)` 单独指定长轴方向，倾角为零时依然适用。若已知投影始终是椭圆，也可用 `coincident(q,ref_axis)` 对齐长轴端点。
- 源草图必须完全约束。单个投影不要求源构成实体；整环投影要求闭合。源依赖允许前向引用，循环报 `E_DEPENDENCY`。源 ID 按源草图局部名称绑定，选择器每次按新几何复核，不保存边号。生成名冲突报错。
- 参考曲线只用于构造，不参与材料、孔或选区。用 `coincident`、`midpoint`、`concentric`、`equal_radius`、`equal_axes` 等约束本地几何；不要对只读参考直接使用 `fix`、`rigid`、`radius`、`diameter`、`major_radius`、`minor_radius` 或 `arc_length`。即使约束冲突，投影坐标也不会被迭代移动。每张草图最多 128 项投影，展开后的点、曲线、坐标、半径和固定方程均计入草图预算。
- 同一会话的重建先尝试复用完整零件和特征，再按方程连通分量比较种子、投影锁定状态、项、权重和目标。完全匹配才复用数值解；变化分量从源码初值求解。仍检查自由度、秩、冲突、残差与轮廓。失败的候选不会替换成功修订的缓存。见[法兰与盖板](../examples/projected-cover.iforge)。

### 轮廓和坐标系

- `extrude`、`revolve`、`pocket` 和 `sweep` 每次使用一个完全约束的材料区域，可带孔；`loft` 的每个截面同样选一个材料区域，各截面孔数须一致。约束重复但相容时可继续。草图内所有未知量都参与自由度检查，包括辅助点和构造几何。
- 线段、圆弧和椭圆弧按端点连接，允许重排与反向遍历。端点距离阈值为 10⁻⁷ mm。开放链、分叉、重复边、退化几何不能直接成体。`profile` 和 `polygon` 保留原来的自动封口规则。
- 最多 64 个闭环。两个环的边界间距必须大于 10⁻⁶ mm；相交、重合或相切均失败。按包含层数决定材料，和输入顺序及绕向无关。最外层深度为 0，偶数层是材料，直接内层是孔，孔内的岛是另一材料区域。
- 只有一个材料区域时默认使用它。多个区域时用 `region(s,id)` 选择外边界上任一曲线名，不用序号，也不能选孔边。每个零件仍只能保留一个实体。下面的两个零件来自同一张草图。

```text
let s = sketch([pt(o,0,0)],
  [scircle(rim,o,8),scircle(bore,o,5),scircle(core,o,2)],
  [fix(o,0,0),radius(rim,8),radius(bore,5),radius(core,2)])
let ring = region(s,rim)
part collar = extrude(ring,4)
part pin = extrude(region(s,core),6)
```

- 缺省时使用操作原有的局部坐标约定。草图显式指定 `origin=(x,y,z)`、`u=(x,y,z)` 或 `v=(x,y,z)` 后，可用于未指定 `axis` 的 `extrude`，也可直接作为 `loft` 中的截面。用 `let f=datum(origin,u,v)` 保存命名基准；`frame=f` 不能与内联的 `origin/u/v` 混用。缺省原点为 `(0,0,0)`，缺省轴为 `(1,0,0)` 和 `(0,1,0)`。两轴须非零且相互垂直，归一化后沿 `u × v` 拉伸。
- 每张草图最多 64 个点、128 条曲线、256 个约束项，含圆半径和椭圆短半轴在内最多 128 个标量未知量、256 个标量方程。局部迭代按方程分组，每组最多 80 次。坐标初值、求解变量和标量目标的绝对值上限为 10⁹。长度和角度残差分别按 10⁻⁸ mm 和 10⁻⁸ rad 判断收敛。

使用[只读草图查询](Agent.md#只读草图查询)检查未完成的草图。该查询允许没有 `part` 的草稿。`eval` 仍要求至少一个有效零件。

## 扫掠和放样

```text
let rail = path([(0,0,0),line((10,0,0)),arc((16,2,0),(20,10,0)),(20,20,0)])
part bent = sweep(rect(4,2),rail,xdir=(0,0,1))
let upper = datum((0,0,20))
part transition = loft([section(circle(10)),section(circle(5),upper)],ruled=true)
```

- 点列形式 `path(points,closed=false)` 以起点开始，跟 1 至 128 段直线或三点圆弧；裸点等价于 `line(end)`。支持空间路径，不自动补线。默认开放，`closed=true` 必须显式回到起点。除闭合处外不允许重复顶点；拒绝零长段和尖角。相邻段及闭合接缝都必须切向同向连续（G1）。
- `sweep(profile,path,xdir=...,at=...,z0=...,guide=...,twist=0,smooth=false)` 将局部 XY 截面原点放在路径起点，局部 +Z 对齐起始切向。初始 +X 取 `xdir` 在法平面的投影，不能传零向量或与切向平行的向量。缺省参考为世界 +X；当单位切向的 X 分量绝对值 ≥ 0.99 时用 +Y。非对称截面建议显式指定。所有扫掠截面都使用局部 XY，不能指定额外草图坐标系。见[带孔弯管](../examples/elbow.iforge)。
- `section(profile,frame=...,origin=...,u=...,v=...,holes=...)` 将局部 XY 轮廓放在指定基准。缺省为零件定义 XY。已有坐标系的草图或选区可以直接传入列表，或用 `section(s,holes=[...])` 指定对应关系，不可再叠加第二个坐标系。
- `loft(sections,ruled=false,at=...,z0=...)` 按列表顺序通过 2 至 32 个截面。默认尝试光顺过渡，`ruled=true` 在相邻截面间做直纹过渡。相邻截面不得相交或重合。放样自动调整轮廓方向和起点，不手动匹配顶点；需要沿指定路径控制方向或扭转时用 `sweep`。见[锥台](../examples/reducer.iforge)。
- 扫掠与放样均生成精确实体并通过既有提交校验。`at` 和 `z0` 只能指定一种。`fanshape spec --topic profiles` 可查看签名。

### 导轨、扭转与变截面

```text
let spine = path([(0,0,0),(0,0,40)])
let guide = path([(8,0,0),(0,6,40)])
let forms = [station(rect(12,4),0),station(rect(10,3),0.35),station(rect(6,2),1)]
part blade = sweep(forms,spine,guide=guide,twist=30,smooth=true)
let loop = path([(20,0),arc((0,20),(-20,0)),arc((0,-20),(20,0))],closed=true)
part seal = sweep(circle(2),loop)
```

1. **方向**：全程局部 +Z 沿主路径前进。无导轨时，从初始 +X 沿直线保持、随圆弧绕其轴转动、沿函数曲线平行移动。`guide` 与 `xdir` 互斥，主路径与导轨必须同为开放或闭合。分别按各自总弧长的同一比例取点 P、Q，局部 +X 取 PQ 在主路径法平面内的单位投影。投影退化即失败。导轨控制方向，不要求截面接触导轨，也不按轨间距缩放。
2. **扭转**：在上述方向基础上，按已走弧长比例绕当前 +Z 施加右手旋转。`twist` 是总角度（−1440° 至 1440°），不会对 360° 取余。闭合路径只接受单个固定轮廓，可带孔；末端坐标系必须与起始坐标系一致，即使轮廓对称也不能留下接缝转角。
3. **站点**：开放路径可以用 2–32 个 `station(profile,t,holes=...)` 替换单截面。`t` 是弧长比例，从 0 到 1 严格递增且含两端，不是段序号。每个环须保持起点和行走方向对应，直线对直线，圆弧或椭圆弧按等参数扫角的有理二次段对应。相邻站点的对应段起始切向夹角必须小于 90°；旋转请用 `twist`，不要错开起点。孔环复用下文的 `holes` 规则，不按最近孔心猜测。
4. **过渡**：默认在相邻站点间按区间内弧长比例 `u` 线性插值对应控制点。`smooth=true` 仅用于多站点，改用 `3u²−2u³`，使局部轮廓变化率在每个站点（含两端）为零。该选项不改变导轨、中心线曲率或扭转速度，不代表任意相邻曲面间的 G1/G2 约束。
5. **校验与限制**：固定无导轨、无扭转的解析开放路径、同类解析平面闭环和开放函数路径上的居中圆截面保留原生管体构造。其他情况以直线、有理二次边或三次样条段表示截面，沿路径自适应构造 Bézier 曲面并缝合为实体；用独立中间位置复核控制点轨迹（误差阈值 `10⁻⁸ mm`，不是全区间误差证明），最多 2048 个侧面片。复杂过渡的边和面可能是样条而非解析圆柱。弯曲折返、孔道交叉、缝合或实体校验失败均不提交。不得以预览三角形或仅比较两个端面代替检查。

见[分色转子](../examples/guided-rotor.iforge)的共用叶片定义、闭合密封圈和[变径弯管](../examples/tapered-elbow.iforge)的带孔截面。后者的 `wall` 为截面上的径向差，不是变径曲面沿法向的等厚偏置。

### 带孔放样

每个截面选定一个外环及其直接包含的所有孔。外环之间放样，孔环分别形成贯穿孔道。截面之间不能新增、消失或合并孔道。

- 一个孔时自动对应。多个孔默认按**每个孔环的局部曲线 ID 集合**匹配，忽略声明顺序、遍历方向和临时拓扑编号。若各截面命名不一致，必须显式匹配，不按最近孔心猜测。
- 显式匹配时，每个 `section` 都要给出 `holes=[...]`。每孔指定该环上任一条曲线的局部 ID，列表的第 n 项与其他截面的第 n 项相连。两个 ID 来自同一孔环、使用外环 ID、遗漏孔、混用显式和隐式匹配都会失败。多区域先用 `region(s,outerId)` 选区。
- 按空间顺序给出截面，反向放样时将整个截面列表反转，保留各自的 `holes`。环对应不代表不会相交。内核检查孔道间及孔道与外壁的间隙、两端开口数、自交和扣除体积。光顺过渡可能超出各截面的外包尺寸，请复核最终包围盒。

[双通道变径件](../examples/twin-reducer.iforge)中两张草图的孔名和声明顺序不同：

```text
let lower = section(base,holes=[feed,ret])
let upper = section(end,origin=(0,0,height),holes=[left_out,right_out])
part reducer = loft([lower,upper],ruled=true)
```

## 等厚抽壳

```text
param wall = 2
part tray = box(80,50,26) | fillet(vertical,7) | shell(wall)
part duct = cyl(12,30,at=(70,0,0)) | shell(wall,open=[top,bottom],side=outward)
```

`shell(t,open=top,side=inward,tag=...)` 在单一实体上按毫米等厚偏置。`t` 必须大于 10⁻⁶ mm。`inward` 保留原外壁并向内挖空；`outward` 以原表面为内壁向外增厚，结果不含原实心材料。相邻偏置面延伸求交，不自动倒圆。开口面由口沿替代，输出仍须为一个有效、封闭、正体积实体。见[按净空定义的托盘](../examples/shell-tray.iforge)。

- `open` 接受一个语义选择器或非空列表。`top/bottom/front/back/left/right` 分别查找世界 +Z/−Z/−Y/+Y/−X/+X 极值平面上外法向一致的唯一平面。倾斜开口可用 `faces(normal=(sin(30),0,cos(30)))`。
- `faces(normal=...,axis=...,type=...,radius=...,area=...,wires=...,x=...,y=...,z=...,unique=true)` 与 `inspect` 面查询共享等值过滤。`normal` 是平面的有向外法向，`axis` 是无向轴，二者互斥；方向用 `x/y/z` 或非零三元向量。`x/y/z` 筛选面积质心坐标，`wires` 为边界环数。`faces` 与 `edges` 不可互换。
- 与只读查询不同，抽壳的每个选择器默认要求唯一。用 `open=faces(axis=z,type=plane,unique=false)` 才会取所有匹配面。零匹配、重复选择、全部移除都不允许。每次重建重新选择，不接受面编号。
- 厚度过大、圆角收缩消失、开口不成立、自交、壁面缺失、无法确认材料所在侧等情况拒绝提交。复杂相交曲面的偏置不保证成功。可减小 `t`、放大原圆角或简化开口后重试。

## 机械特征

- `hole(d, depth=through|number, at=..., face=top|bottom|front|back|left|right, cbore, cbdepth, csink, angle, tag)`。
- `slot(length,width,depth=...,at=...,face=...,tag=...)`。
- `pocket(profile,depth,at=...,face=...,tag=...)`。
- [`lighten(wall,tool_r,face=top,depth=through,hole_wall=...,ribs=...,rib_width=...,keep=...,tag=...)`](#平板减重)。
- `fillet(edges,r,tag=...)`、`chamfer(edges,w,tag=...)`。

`hole`、`slot`、`pocket` 表示封闭入口。整个切入截面须在工件对应极值平面上的材料内部，距外轮廓、已有开口和其他入口均须大于 10⁻⁶ mm。相切、共边、越界或与其他开口重叠会失败。`pocket` 和 `revolve` 的轮廓点及圆弧中点使用局部 XY 坐标，Z 偏差在 10⁻⁷ mm 内归零，超出则拒绝。`extrude` 仍可使用共面的三维轮廓。

- `through` 按已复核的工件轴向跨度构造刀具，并检查刀具范围内没有残留实体。贯穿方向允许遇到空腔。
- 数值深度要求切削后仍有完整底面。底面与沉孔台肩按实际缺失区域和面积双重检查，面积误差限内的可分辨小孔也会导致失败。盲切的底面和入口之间可能存在内部空腔，底面检查不保证整段材料连续。
- 从 [只读特征查询](Agent.md#机械特征和面邻接)重建时，复合孔用 `diameter` 作 `d`，`recess_diameter` 作 `cbore` 或 `csink`，`recess_depth` 作 `cbdepth`，锪孔的 `angle_deg` 作 `angle`。盲孔 `depth` 用总深度而非 `straight_depth`，贯穿用 `through`。长圆槽用 `slot`，封闭矩形盲槽用 `pocket(rect(...),...)`；先将世界坐标转到目标工作面。`subtype` 是 `inspect` 的过滤字段，不是脚本参数。见[加工镶板](../examples/machined-insert.iforge)。
- 沉孔台肩和锪孔的过渡深度必须严格小于名义孔深，贯穿孔以工件轴向跨度为上限。刀具延伸量不参与设计尺寸判定。锪孔锥面结束处需过渡到直孔，锥底恰好与局部出口重合时会被拒绝。
- 如需敞口槽、边缘缺口或切穿壳体的一侧壁，使用显式 `cut`，见 `examples/enclosure.iforge`。

入口极值针对**当前实体**，并非沿切削方向自动查找每个局部台面。新增凸台可能使顶面移到目标台面上方。可定位单个失败成员时查看 `error.argument.machining`：`member` 从 1 起，`uv` 是工作面坐标，`entry` 和外法向 `normal` 在零件定义空间中，`diameter` 是名义孔径。极值面的覆盖检查未通过时，原因给出实际覆盖面积与刀具截面积（mm²）。整批布尔失败不猜成员。先核对工作面、工序、已有开口与底面；改显式切除时，`hole(d=9)` 对应 `cyl(d=9,h=...)`，不是以半径为首参的 `cyl(9,...)`。还要复核轴向、深度、台肩、锥面及实际孔径。

### 平板减重

`lighten` 从当前板件的实际轮廓生成可切削的窗口或盲腔。先加工通孔和贯穿槽，再减重，最后做沉孔、倒角等局部处理。筋与保护区只保留已有材料，不会填孔或增加材料。

```text
param rib = 4
part bracket = box(80,50,6)
  | hole(d=12,tag=bore)
  | lighten(wall=4,tool_r=2,hole_wall=5,
            ribs=path([(-40,0),(40,0)]),rib_width=rib,tag=windows)
  | chamfer(edges(from=windows,rim=top_inner),0.3)

part cover = box(100,60,6)
  | lighten(wall=4,tool_r=3,depth=4,
            keep=[keepout(rect(16,10)),keepout(circle(5),at=grid(2,2,64,34))])
```

- 输入必须是单个等厚实体，沿切削方向各有一个平行端面，侧壁垂直于端面。支持直线、圆弧和整圆边界，包括异形板和贯穿内环。不支持已有盲腔、台阶、斜壁、椭圆或样条边界。`face` 使用与 `pocket` 相同的六个轴向工作面，坐标原点不跟随板件平移；筋和保护区使用该面的局部 `(u,v)`，不接受独立草图坐标系。
- `wall` 是外缘最小留量，`hole_wall` 是每个内环的最小留量，默认等于 `wall`。`tool_r` 是刀具半径，不是直径。`ribs` 可传单条 `path` 或非空列表；直线和 `arc(mid,end)` 可混用、相交，闭合时须显式回到起点。`rib_width` 为完整筋宽，必须与 `ribs` 同时给出。两种留量、刀具半径和半筋宽均须大于 10⁻⁶ mm。
- `keep` 可传单个 `keepout(profile,at=...)` 或非空列表。轮廓可用直线和圆弧组成的封闭轮廓、圆、已求解的草图或选定区域。`at` 省略时位于原点，也可用点、点列或阵列。保护范围是轮廓本身与材料的交集，不自动增加 `wall`。需要额外净距时直接放大保护轮廓。
- 默认 `depth=through`。数值深度从所选端面向内量，必须留下完整底板。贯穿后若孔座或保护区脱离主体，操作失败；用筋连接外框，或改为盲切。可在贯穿减重后再次减重，前提是结果仍满足等厚条件；前次窗口此时作为内环。

计算先把外缘、孔边和筋线的留量各增加一个刀具半径，同时排除保护区及其刀具半径邻域，得到刀心可达区域。再用刀具圆盘扫过这些区域，合并重叠的扫掠范围后切除。过窄通道可能分裂或消失；没有正面积刀心区域时会报错，不自动缩小刀具或留量。单次最多 128 条筋线段、64 个展开后的保护区、192 条入口及保护边、512 条刀心边、128 个型腔，另受总计算预算限制。

见[交叉筋轴承板](../examples/lighten-plate.iforge)与[减重结果查询](Agent.md#减重结果查询)。报告按每一步实际切除的体积计算比例，不代表整件累计减重率、结构强度或完整的加工可行性检查。

## 定位和阵列

```text
part flange = cyl(d=100,h=12)
  | hole(d=8, at=radial(6,r=38))
```

支持 `move(x,y,z)`、`rotate(axis,angle)`、`mirror(axis)`、`align(axis,side,value)`；位置集合支持显式点集、`linear(n,step=(x,y))`、`grid(nx,ny,dx,dy)`、`radial(n,r,angle=0)`。每个加工阵列须有 1 至 1024 个互异位置，零步长或零跨度导致重复放置会被拒绝。组合刀具和外层阵列展开后同样最多 1024 个实体。每个刀具实例都要产生有效结果，零件最终只能留下一个有效实体。超过几何计算预算会返回 `E_BUDGET`。

## 语义选择器

拓扑编号只用于当前修订的诊断，不是稳定引用：

```text
fillet(vertical, 3)
chamfer(top_outer, 1)
fillet(edges(axis=z,length>20), 2)
chamfer(edges(type=circle,radius=5,unique=true), 0.5)
chamfer(edges(from=mounts,rim=top_inner), 0.5)
```

命名选边器有 `vertical`、`horizontal`、`top`、`bottom`、`top_outer`、`top_inner`、`bottom_outer`、`bottom_inner`、`all`。过滤器支持方向、类型、长度、半径、坐标、法向、相邻面类别、轮廓和特征 tag。`type=line|circle|ellipse` 按支撑曲线类型筛选，`edges(type=ellipse,major_radius=28,minor_radius<20,z=7)` 按世界中心及半轴筛选椭圆边（含裁剪弧），不使用圆的 `radius`。`normal=x` 匹配任意相邻平面的法向平行于 X 的边。`unique=true` 要求只匹配一个对象；零匹配或多匹配返回 `E_SELECTION` 和候选信息，不擅自选择。

`edges(from=tag)` 匹配该标签仍能追踪到的后继边。一条边可以保留多个来源。用 `inspect` 指定 `part` 和 `query.kind=edges` 可查看每条边的 `origins`、标签映射和 `history.deleted`。删除列表仅表示没有后继边的标签。特征重建时重新计算引用，无法保证永久命名。需要单一候选时加 `unique=true`。

## 参数修改、事务和错误

CLI：

```powershell
fanshape eval part.iforge --set width=160 --save part-v2.iforge
```

引擎只替换参数表达式的源范围，保留注释和其他排版。候选重建和拓扑、自交、数值及特征检查全部成功后才提交修订；错误响应含 `code`、`line`、`feature`、`reason`、`suggestion`、`revision` 和 `state_changed`。

每次调用读取明确的源文件。保留原件，使用 `--save` 另存新版本；需要恢复时重新打开上一次成功保存的设计。存在外部依赖时使用 `--bundle` 创建可迁移项目。

## 导出和限制

支持 `.iforge`、`.step`/`.stp`、`.brep`、`.stl`、`.fscene` 和 `.png`。STEP/BREP 直接来自 B-Rep；STL/PNG 和[渲染场景](Agent.md#工程视图与场景交接)由独立三角化生成。多零件和显式装配在 PNG 中自动分色，STEP/STP 同时写入名称和表面颜色；BREP/STL 不携带这些样式。按全场景可见名排序后分色，再应用 `part` 过滤。相同定义的不同实例也可区分；改尺寸、位姿或视角不换色，增删、改名可能重排。颜色不参与几何计算，也不作为选择器。v0.1 不生成 FCStd，不提供任意 Python，也不支持受力动力学、连续碰撞检测、交互式草图编辑器或完整曲面工作台。

## 坐标细节

`face` 确定切入平面和方向。原点为该平面与对应全局坐标轴的交点。工件平移时，加工位置同样需要使用全局工作面坐标。`at=(u,v)` 对应的方向如下。

| face | u 方向 | v 方向 | 进给方向 |
|---|---|---|---|
| top | +X | +Y | −Z |
| bottom | +X | −Y | +Z |
| front | +X | +Z | +Y |
| back | +X | −Z | −Y |
| left | +Z | +Y | +X |
| right | −Z | +Y | −X |

`grid` 的 `dx` 和 `dy` 是首末位置的总跨度。`linear` 首点为原点。`radial` 在完整圆周上均布，`angle` 是起始角。`at` 和 `z0` 互斥。`mirror(x)` 沿法向 X 的平面镜像。`align(x,min,12)` 将 X 最小值移动到 12。`extrude` 默认从 XY 轮廓沿正 Z 拉伸，`revolve` 按半径和轴向高度解释二维坐标。使用 `axis=x` 或 `axis=y` 将输出正轴对齐对应轴。

命名侧重可读性，推荐 ASCII 字母、数字和下划线，首字符不能为数字。单行多个声明用分号分隔。圆柱及二维圆恰好指定 `r` 或 `d` 之一。`cbore`、`csink` 是直径，`cbdepth` 是沉孔深度，`angle` 是锥形锪孔的包含角。`depth` 默认贯穿，盲孔深度需小于该轴的包围盒厚度。槽长含两端半圆，且必须大于槽宽。

基准表达式按事务共享求值，最多 128 层、4096 个不同节点；消费者和别名不占层数。无效基准几何报 `E_DATUM`。草图查询的 `points.*.definition` 是定义坐标，旧 `world` 字段仅为弃用的同值别名，不能当作装配世界位置。活动设计可用 `{"kind":"sketch","name":"s","instance":"installed"}` 读取匹配实例的 `points.*.solved_world`。
