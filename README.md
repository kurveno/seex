<div align="center">
  <img src="assets/icons/seex.svg" alt="seex logo" width="160"/>
</div>

<h1 align="center">seex</h1>

<p align="center">
  <b>批量导出立创商城元件为 Altium Designer、KiCad、Cadence 可直接使用的库</b>
</p>

<div align="center">

[![release](https://img.shields.io/github/v/release/kurveno/seex?display_name=tag)](https://github.com/kurveno/seex/releases) [![license](https://img.shields.io/badge/license-Non--Commercial-blue)](LICENSE) [![CI](https://img.shields.io/github/actions/workflow/status/kurveno/seex/ci.yml)](https://github.com/kurveno/seex/actions/workflows/ci.yml) [![downloads](https://img.shields.io/github/downloads/kurveno/seex/total)](https://github.com/kurveno/seex/releases)

![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust&logoColor=white) ![GPUI](https://img.shields.io/badge/UI-gpui_0.3_%2B_gpui--component_1.0-8b5cf6) ![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux%20%7C%20macOS-0078D6?logo=windows&logoColor=white) ![tokio](https://img.shields.io/badge/Async-tokio-14b8a6) ![reqwest](https://img.shields.io/badge/HTTP-reqwest-2ea44f)

</div>

<p align="center">
  <a href="./README.en.md">English</a> | <a href="./README.md">简体中文</a>
</p>

> [!WARNING]
> 请务必人工核对 `seex` 导出的元件后再使用。`seex` 不保证所有导出结果都完全可用。
> 如果发现导出的元件无法正常使用，请[提交 Issue](https://github.com/kurveno/seex/issues/new)，并尽量附上截图和元件编号，方便尽快定位和修复。
> 现在很多人都借助 AI 完成工作，但 AI 同样可能出错——请务必人工复核，或让具备视觉能力的模型再检查一遍。

## ✨ 功能与工作流

<div align="center">
  <img src="imgs/workflow-zh.svg" alt="npnp/seex 工作流：立创商城编号 → seex / npnp → KiCad、Altium、Cadence" width="900"/>
</div>

## 📸 界面预览

<details>
  <summary><b>seex 界面预览（点击展开）</b></summary>

<table align="center">
  <tr>
    <td align="center"><a href="imgs/seex_layout/zh/1.png"><img src="imgs/seex_layout/zh/1.png" alt="收集页" width="210" /></a></td>
    <td align="center"><a href="imgs/seex_layout/zh/2.png"><img src="imgs/seex_layout/zh/2.png" alt="导出页" width="210" /></a></td>
    <td align="center"><a href="imgs/seex_layout/zh/3.png"><img src="imgs/seex_layout/zh/3.png" alt="库管理页" width="210" /></a></td>
    <td align="center"><a href="imgs/seex_layout/zh/4.png"><img src="imgs/seex_layout/zh/4.png" alt="设置页" width="210" /></a></td>
  </tr>
  <tr>
    <td align="center"><sub>收集</sub></td>
    <td align="center"><sub>导出</sub></td>
    <td align="center"><sub>库管理</sub></td>
    <td align="center"><sub>设置</sub></td>
  </tr>
</table>

</details>

## 🧩 导出示例

<details>
  <summary>KiCad 符号与封装示例</summary>

<table>
  <tr>
    <td><img src="imgs/showcase/kicad/sch_pcb/sch_pcb_1.png" alt="KiCad 符号与封装示例 1" width="280" /></td>
    <td><img src="imgs/showcase/kicad/sch_pcb/sch_pcb_2.png" alt="KiCad 符号与封装示例 2" width="280" /></td>
    <td><img src="imgs/showcase/kicad/sch_pcb/sch_pcb_3.png" alt="KiCad 符号与封装示例 3" width="280" /></td>
  </tr>
  <tr>
    <td><img src="imgs/showcase/kicad/sch_pcb/sch_pcb_4.png" alt="KiCad 符号与封装示例 4" width="280" /></td>
    <td><img src="imgs/showcase/kicad/sch_pcb/sch_pcb_5.png" alt="KiCad 符号与封装示例 5" width="280" /></td>
    <td><img src="imgs/showcase/kicad/sch_pcb/sch_pcb_6.png" alt="KiCad 符号与封装示例 6" width="280" /></td>
  </tr>
</table>

</details>

<details>
  <summary>KiCad 3D 模型示例</summary>

<table>
  <tr>
    <td><img src="imgs/showcase/kicad/3d_models/SOT-89-3.png" alt="SOT-89-3" width="280" /></td>
    <td><img src="imgs/showcase/kicad/3d_models/TSSOP-20.png" alt="TSSOP-20" width="280" /></td>
    <td><img src="imgs/showcase/kicad/3d_models/QFN-80.png" alt="QFN-80" width="280" /></td>
  </tr>
  <tr>
    <td><img src="imgs/showcase/kicad/3d_models/SOIC-8.png" alt="SOIC-8" width="280" /></td>
    <td><img src="imgs/showcase/kicad/3d_models/SOIC-14.png" alt="SOIC-14" width="280" /></td>
    <td><img src="imgs/showcase/kicad/3d_models/LQFP-48.png" alt="LQFP-48" width="280" /></td>
  </tr>
</table>

</details>

<details>
  <summary>Altium SCH + 3D 模型库示例</summary>

<table>
  <tr>
    <td><img src="imgs/showcase/ad/sch_3d/2N2222AU.png" alt="2N2222AU" width="280" /></td>
    <td><img src="imgs/showcase/ad/sch_3d/CH32V003F4P6.png" alt="CH32V003F4P6" width="280" /></td>
    <td><img src="imgs/showcase/ad/sch_3d/ESP32-S31NRV16.png" alt="ESP32-S31NRV16" width="280" /></td>
  </tr>
  <tr>
    <td><img src="imgs/showcase/ad/sch_3d/NE555DR.png" alt="NE555DR" width="280" /></td>
    <td><img src="imgs/showcase/ad/sch_3d/SN74HC04DR.png" alt="SN74HC04DR" width="280" /></td>
    <td><img src="imgs/showcase/ad/sch_3d/STM32F103C8T6.png" alt="STM32F103C8T6" width="280" /></td>
  </tr>
</table>

</details>

<details>
  <summary>Altium PCB 示例</summary>

<table>
  <tr>
    <td><img src="imgs/showcase/ad/pcd/sot89-3.png" alt="sot89-3" width="280" /></td>
    <td><img src="imgs/showcase/ad/pcd/tssop-20.png" alt="tssop-20" width="280" /></td>
    <td><img src="imgs/showcase/ad/pcd/qfn-80.png" alt="qfn-80" width="280" /></td>
  </tr>
  <tr>
    <td><img src="imgs/showcase/ad/pcd/soic-8.png" alt="soic-8" width="280" /></td>
    <td><img src="imgs/showcase/ad/pcd/soic-14.png" alt="soic-14" width="280" /></td>
    <td><img src="imgs/showcase/ad/pcd/lqfp-48.png" alt="lqfp-48" width="280" /></td>
  </tr>
</table>

</details>

## 🖥️ 支持的 EDA 版本

<div align="center">
  <img src="imgs/versions-zh.svg" alt="支持的 EDA 版本：KiCad 9.0 ~ Latest、Altium Designer 23.x ~ Latest、Cadence SPB 25.1 ~ 26.1" width="900"/>
</div>

## 📖 项目历程

<div align="center">
  <img src="imgs/family-zh.svg" alt="npnp/seex 家族树：nlbn 已停止维护，npnp 与 seex 仍在维护" width="900"/>
</div>

### 💬 一点吐槽

<div align="center">
  <img src="imgs/grumble-zh.svg" alt="一点小吐槽：市面上多了许多“相似”项目，但换皮售卖基础工具真的太没品了" width="900"/>
</div>

## 🤝 贡献

<div align="center">
  <img src="imgs/contributing-zh.svg" alt="你可以来帮忙：设计师、维护者、Token 花不完、每个人；提交 PR 的作者必须是现实存在的活人" width="900"/>
</div>

## 🙏 致谢

以下排名不分先后，仅按照软件开发时的时间线进行排序。

### 📚 参考

- [`easyeda2kicad`](https://github.com/uPesy/easyeda2kicad.py)@[uPesy](https://github.com/uPesy) — 虽然只支持 `KiCad`，但给了我一部分灵感；市面上绝大多数 `KiCad` 的 `easyeda` 导入插件都是基于它开发的。
- [`IPC-7352(2023)`](https://dokumen.pub/qdownload/ipc-7352-generic-guideline-for-land-pattern-design.html) — 用于 `3D` 模型重建。

### 💛 感谢

- **菊猫大佬** — 赠送给我一部分 `TOKEN`；虽然也自费购买了一部分，但是最后算下来也属于半买半送了。那个时候 `opus 4.6` 还很好用，猛蹬 `opus 4.6`，实现了很多功能，打下了好的基础。
- [**emoji 老弟**](https://github.com/z217-cpu) — 帮忙测试了多平台兼容性，从项目伊始直至现在都一直在帮我测试，非常感谢！
- [**🐏🐏**](https://github.com/Cloud-Lightning) — 曾在多个项目里使用 `seex`，并且给了我非常多的实用建议，非常感谢！
- [**c大佬**](https://github.com/linHx54) — 为软件提供了导出 `Cadence` 的支持，同时还提供了 `3D` 模型的重建功能，`3D` 模型不再附带云纹或者文字 `Logo`；非常感谢！
- **微信 `1` 群和 `2` 群的所有群友** — 并没有反感我在群里发布 `seex` 和 `npnp` 的更新事宜，相反却十分捧场，非常感谢！
- **所有用户** — 如果没有你们的下载与 `star`，可能这个项目会被我搁置，非常感谢！

## 📄 许可证

本项目采用自定义的 **seex Non-Commercial Share-Alike License 1.0**：允许学习、修改与再分发，但**禁止任何形式的商业使用**，且修改后的作品需以相同许可共享。完整条款请参阅 [LICENSE](LICENSE)。

`seex` 使用了多个开源 Rust crate 作为依赖（完整列表见 [Cargo.toml](Cargo.toml) 与 [Cargo.lock](Cargo.lock)）。这些第三方 crate 各自遵循其原项目的许可证，`seex` 的许可证仅适用于本项目自身的代码。

> [!NOTE]
> 项目源码虽已完全公开，但请务必遵循 [LICENSE](LICENSE) 进行使用。

## ©️ 版权声明

`Altium`、`Altium Designer` 是 Altium Limited 的商标；`Cadence`、`OrCAD`、`Allegro` 是 Cadence Design Systems, Inc. 的商标；`立创商城`、`立创EDA`、`嘉立创` 是深圳嘉立创科技集团股份有限公司的商标。`KiCad` 是 KiCad 项目及其开发者社区的名称与标识，代码以 GPL 发布。本项目与上述公司及项目均无隶属或关联关系，相关名称仅用于说明兼容性。

## ⭐ Star History

[![Star History Chart](https://api.star-history.com/chart?repos=kurveno/seex&type=date&legend=top-left)](https://www.star-history.com/?repos=kurveno%2Fseex&type=date&legend=top-left)
