# ForgeScript v0.1

ForgeScript 是有限、声明式的机械建模语言。它没有任意函数、循环、脚本执行、文件访问、Shell、Python 或动态库加载能力。一个 `.iforge` 文件包含 `param`、`let` 和 `part` 声明；引擎对整个源文件进行确定性求值。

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

`param` 必须是有限数值；`let` 可为数值、点集、位置模式、轮廓或几何表达式；`part` 的结果必须是一个有效、封闭、正体积实体。

## 管道

几何特征通过 `|` 接在前一个实体后：

```text
part plate = box(100, 60, 10)
  | fillet(vertical, 4)
  | hole(d=6.5, depth=through, at=grid(2, 2, 76, 36))
```

`add`、`cut`、`intersect`、`move`、`rotate`、`mirror`、`align`、`hole`、`slot`、`pocket`、`fillet`、`chamfer` 是管道特征。基础实体和 `extrude`、`revolve` 可以作为管道输入或独立表达式。

## 基础实体和轮廓

注册表的可执行签名由 `induforge-lang` 生成；运行 `induforge spec --topic core` 可查看操作参数顺序。`?` 表示可选参数，`|` 前缀表示管道操作。

- `box(w,l,h, at=..., z0=...)`
- `cyl(r=...|d=..., h=..., at=..., z0=...)`
- `cone(r1,r2,h,...)`、`sphere(r,...)`、`torus(r,tube,...)`、`pipe(ro,ri,h,...)`
- `circle(r=...|d=...)`、`rect(w,l)`、`polygon(points)`、`profile(points)`
- `extrude(profile,h,axis=z,z0=...,at=...)`
- `revolve(profile,angle=360,axis=z,at=...)`

轮廓点可以是 `(x,y)` 或 `(x,y,z)`。`line(end)` 和 `arc(mid,end)` 作为 `profile`/`polygon` 的后续段。首尾不同的轮廓自动以直线封闭；自交轮廓会被精确内核拒绝。

## 机械特征

- `hole(d, depth=through|number, at=..., face=top|bottom|front|back|left|right, cbore, cbdepth, csink, angle, tag)`。
- `slot(length,width,depth=...,at=...,face=...,tag=...)`。
- `pocket(profile,depth,at=...,face=...,tag=...)`。
- `fillet(edges,r,tag=...)`、`chamfer(edges,w,tag=...)`。

孔槽切入截面必须落在实体对应包围盒极值平面的材料范围内。此检查包括已有开口，无法保证盲孔不会穿进内部空腔。若设计意图是开口缺口，使用显式 `cut`；引擎不会把越界机械特征静默当成有效孔。

## 定位和阵列

```text
part flange = cyl(d=100,h=12)
  | hole(d=8, at=radial(6,r=38))
```

支持 `move(x,y,z)`、`rotate(axis,angle)`、`mirror(axis)`、`align(axis,side,value)`；位置集合支持显式点集、`linear(n,step=(x,y))`、`grid(nx,ny,dx,dy)`、`radial(n,r,angle=0)`。阵列有 1024 个位置上限，每个零件的几何表达式有求值预算，以避免 Agent 生成失控模型。

## 语义选择器

拓扑编号只用于当前修订的诊断，不是稳定引用：

```text
fillet(vertical, 3)
chamfer(top_outer, 1)
fillet(edges(axis=z,length>20), 2)
chamfer(edges(type=circle,radius=5,unique=true), 0.5)
chamfer(edges(from=mounts,rim=top_inner), 0.5)
```

命名选择器有 `vertical`、`horizontal`、`top`、`bottom`、`top_outer`、`top_inner`、`bottom_outer`、`bottom_inner`、`all`。过滤器支持方向、类型、长度、半径、坐标、法向、相邻面类别、轮廓和特征 tag。`normal=x` 匹配任意相邻平面的法向平行于 X 的边。`unique=true` 要求只匹配一个对象；零匹配或多匹配返回 `E_SELECTION` 和候选信息，不擅自选择。

## 参数修改、事务和错误

CLI：

```powershell
induforge eval part.iforge --set width=160 --save part-v2.iforge
```

MCP：

```json
{"name":"eval","arguments":{"set":{"width":160}}}
```

引擎只替换参数表达式的源范围，保留注释和其他排版。候选重建、验证成功后才提交修订；错误响应含 `code`、`line`、`feature`、`reason`、`suggestion`、`revision` 和 `state_changed`。

`tx` 支持 `checkpoint`、`rollback`、`undo`、`reset`。检查点保存设计源快照而不是跨会话的 OCCT 句柄。

## 导出和限制

支持 `.iforge`、`.step`/`.stp`、`.brep`、`.stl` 和 `.png`。STEP/BREP 直接来自 B-Rep；STL/PNG 由独立三角化生成。v0.1 不生成 FCStd，不提供任意 Python，也不支持装配、Sketcher 或完整曲面工作台。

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
