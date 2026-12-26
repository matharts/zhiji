/** 官网以已记录的桌面能力组织内容，不把演示或开发中的功能当作正式能力。 */
export interface ProductFeature {
    id: string;
    title: string;
    summary: string;
    items: readonly string[];
    guide: string;
}

export const productFeatures: readonly ProductFeature[] = [
    { id: 'input', title: '取数与校时', summary: '从已有资料出发，确认后再落盘。', items: ['公历、农历与干支反推三种入口', '公历取数可选填出生地，结合时区、经度及真太阳时校正', '反推候选与公历重复当地时间均由你确认', '取数结果回填后，仍可手动调整参数', '紫占支持随机起盘或按设备本地时间起盘'], guide: 'start' },
    { id: 'chart', title: '盘面与显示', summary: '把需要的信息，放在同一张命盘上。', items: ['十二宫、星曜、大限与流年同盘观察', '单双列布局与侧栏显隐', '盘面配色和显示项目可调整', '界面与命盘分别选择简体或繁体'], guide: 'view' },
    { id: 'flight', title: '飞宫与自化', summary: '从宫位出发，追踪星曜之间的联系。', items: ['按宫位观察禄、权、科、忌的去向', '生年四化与自化分别筛选', '向心、离心自化独立显示', '结合盘面标注留存观察'], guide: 'view' },
    { id: 'annotation', title: '标注与复盘', summary: '把判断过程写在盘面上。', items: ['线条、箭头、形状与文字标注', '移动与调整已有标注', '撤销、重做与标注显隐', '标注随命例保存，随盘面导出'], guide: 'annotate' },
    { id: 'draft', title: '命例与文件', summary: '从上次的盘面，接着研究。', items: ['.ziwei 保存命盘、显示状态、批注、标注与起盘来源', '临时命例与已保存命例无缝切换，支持新建、打开、保存与另存为', '未保存离开、旧版升级与文件覆盖前提供确认'], guide: 'save' },
    { id: 'export', title: '图片与分享', summary: '让盘面的结果走出工作区。', items: ['导出 PNG 图片', '导出倍率可选 1×、2×、3×', '直接复制 2× 盘面图片到剪贴板', '可编辑内容另存为命例'], guide: 'export' },
    { id: 'workspace', title: '桌面工作习惯', summary: '适配你的看盘方式与操作节奏。', items: ['日间与夜晚外观', '界面字号与动态效果设置', '记忆窗口尺寸、位置与布局', '文件与标注操作支持键盘快捷键'], guide: 'shortcuts' },
    { id: 'support', title: '更新与帮助', summary: '常用帮助就在应用里。', items: ['离线使用帮助与平台快捷键', '手动检查更新与自动更新设置', '复制版本和运行环境信息', '本地诊断日志与问题反馈入口'], guide: 'help' },
];
