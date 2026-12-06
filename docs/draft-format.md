# 草稿格式 v4

草稿文件是 UTF-8 JSON，只接受 `version` 为 `4` 的文档。显示、配色、标注和批注的磁盘结构由 `src/draft/format.rs` 单独定义，运行时类型通过显式转换进入和离开这一层；版本根和排盘输入/飞宫数值字段属于既有稳定结构。标注历史使用的 MessagePack 序列化不属于草稿格式。

顶层和所有对象都拒绝未知字段。读取顺序不参与兼容承诺，但数组顺序和字段值参与。当前不存在可供插件或未来版本保存扩展数据的保留字段。

## 顶层

```json
{
  "version": 4,
  "input": {},
  "display": {},
  "palette": {},
  "flying": null,
  "marks": [],
  "visible": true
}
```

| 字段 | 必需 | 类型 | 规则 |
| --- | --- | --- | --- |
| `version` | 是 | 整数 | 必须等于 `4`，否则拒绝读取和保存 |
| `input` | 是 | 对象 | 见[排盘输入](#排盘输入) |
| `display` | 是 | 对象 | 见[显示](#显示) |
| `palette` | 是 | 对象 | 见[配色](#配色) |
| `flying` | 是 | 对象或 `null` | `null` 表示未选飞宫 |
| `marks` | 是 | 数组 | 盘面通用标注，允许为空 |
| `visible` | 是 | 布尔 | 盘面通用标注是否显示 |
| `comments` | 否 | 数组 | 省略等同空数组；空数组不会写出 |

## 排盘输入

下列十个字段均为必需字段。可缺省的选项写作 `null`，不能省略键。

```json
{
  "female": false,
  "stem": null,
  "branch": null,
  "ziwei": null,
  "month": null,
  "hour": null,
  "main": null,
  "decade": null,
  "yearly": null,
  "show_location_stars": true
}
```

`female` 和 `show_location_stars` 为布尔；其余数值字段为 `null` 或对应的零基索引/月份值。解码后仍执行既有范围、年干支配对及飞宫校验。

选中生年地支时，必须同时选择阴阳相配的生年天干。地支留空时，可以只选天干，也可以将两个字段都留空。

`main` 为 `null` 时，由已选的月份和时辰推算命宫。非空值优先作为命宫并原样保存。历史文件的非空值可能来自手选或旧版月时推算，v4 未区分来源。重选月或时后，若两项齐全，就恢复推算并保存 `main: null`。

## 飞宫

```json
{
  "branch": 2,
  "stars": ["廉貞", "破軍", "武曲", "太陽"]
}
```

`branch` 为地支零基索引，`stars` 固定四项并保持禄、权、科、忌顺序。v4 固定使用以下拼写，界面简繁设置不影响保存值。

紫微、天機、太陽、武曲、天同、廉貞、太陰、貪狼、巨門、天梁、破軍、左辅、右弼、文昌、文曲。

## 显示

```json
{
  "laiyin": true,
  "stem": true,
  "branch": true,
  "palace": true,
  "yearly": true,
  "birth": [true, true, true, true],
  "self_transform": [true, true, true, true]
}
```

前五个字段和两个四元素数组均为必需。数组顺序固定为禄、权、科、忌。

| 字段 | 必需 | 取值 |
| --- | --- | --- |
| `self_direction` | 否 | `all`、`none`、`inward`、`outward` |

`self_direction` 省略等同 `all`；值为 `all` 时不会写出。

## 配色

```json
{
  "colors": [
    [34, 139, 34],
    [128, 0, 128],
    [15, 120, 230],
    [248, 68, 55]
  ],
  "opacity": [255, 255, 255, 255]
}
```

`colors` 和 `opacity` 都固定四项，顺序为禄、权、科、忌。每个颜色是三个 `0..=255` 整数组成的 RGB 数组；透明度是单个字节。

## 标注

每个标注对象固定为：

```json
{
  "ink": "Indigo",
  "weight": "Medium",
  "stroke_width": 2.5,
  "kind": {"Rectangle": [[100.0, 120.0], [180.0, 200.0]]}
}
```

### `ink`

内置值固定为 `Red`、`Orange`、`Yellow`、`Green`、`Blue`、`Black`、`Indigo`、`Teal`、`Jade`、`Violet`、`Gold`、`Graphite`。自定义颜色固定为：

```json
{"Custom": [18, 52, 86]}
```

### `weight`

固定为 `Thin`、`Medium`、`Thick`。

### `kind`

标注种类使用外部标记枚举，名称与数据形状固定如下：

```json
{"Pen": [[0.0, 0.0], [1.0, 2.0]]}
{"Highlighter": [[0.0, 0.0], [1.0, 2.0]]}
{"Line": [[0.0, 0.0], [10.0, 20.0]]}
{"Arrow": [[0.0, 0.0], [10.0, 20.0]]}
{"Rectangle": [[0.0, 0.0], [10.0, 20.0]]}
{"Ellipse": [[0.0, 0.0], [10.0, 20.0]]}
{"Text": {"origin": [20.0, 30.0], "value": "文字", "size": 18.0}}
```

每个点是按 `[x, y]` 保存的二元素浮点数组，原点在边长 660 点的命盘左上角。窗口缩放和 PNG 像素倍率在显示与输出时应用。路径点的顺序属于内容，不得重排。解码后仍执行描边、坐标、数量和文字限制校验。

## 批注

```json
{
  "position": [180.0, 240.0],
  "title": "财富",
  "body": "先看财帛宫",
  "marks": [],
  "visible": false
}
```

| 字段 | 必需 | 默认 | 规则 |
| --- | --- | --- | --- |
| `position` | 是 | 无 | 二元素盘面坐标 |
| `title` | 是 | 无 | 非空、单行，受既有长度限制 |
| `body` | 是 | 无 | 受既有长度限制 |
| `marks` | 否 | 空数组 | 省略等同空数组；空数组不会写出 |
| `visible` | 否 | `true` | 省略等同显示，`true` 不会写出 |

`comments` 中每个批注都使用上述对象，批注数量和各标注层仍执行现有资源限额。

## 兼容规则

- v4 只接受精确版本，不自动迁移旧版或未来版本。未知版本在替换当前工作区之前失败。
- 字段名、枚举拼写、数组维度、`null`/缺省语义发生变化都属于格式变化。必须提升版本并提供读取、写回和未知版本回归，不能静默改写 v4。
- v4 拒绝未知字段，也不保留未知字段。新增字段不能依赖旧读取器忽略它。
- 运行时结构改名或重构时，只修改转换代码；磁盘 DTO 和本文件的字段名保持不变。
- `tests/fixtures/draft/v4-before-validation.ziwei` 是独立保存的历史样例。不得为了通过测试重新生成或改写；只有明确升级格式时才增加新样例。
- 正常读写继续写出当前的 `version`、`input`、`display`、`palette`、`flying`、`marks`、`visible`，并在有批注时写出 `comments`。空的可省略字段按上表省略。
