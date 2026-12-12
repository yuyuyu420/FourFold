# 贡献指南

## 提交信息

使用 [Conventional Commits](https://www.conventionalcommits.org/zh-hans/)，格式：

```text
<type>(<scope>): <中文简述>

[可选正文]
```

- **type**：`feat` `fix` `docs` `style` `refactor` `perf` `test` `build` `ci` `chore` `revert`
- **scope**：可选，如 `ui` `native` `readme` `release`
- 简述使用祈使语气，不超过 50 字，不以句号结尾。

示例：

```text
feat(ui): 2.4.1 选项开关化与实时解密速度
fix: 2.4.5+6 恢复原始归档树与多文件选择
docs(readme): 重做主页，加入截图、功能表与菜单说明
```

## 分支与 PR

1. 从 `main` 切出 `feat/<主题>` 或 `fix/<主题>`。
2. 一个 PR 只做一件事；先跑测试再提交。
3. PR 描述写清动机、行为变化和验证方式。

## 本地验证

```powershell
# Flutter
cd FourFold
flutter analyze
flutter test

# Rust
pwsh -File FourLayerExtractor.Native/tools/native-build.ps1 -CargoArgs @('test','--locked')

# 发布构建
pwsh -File portable/tools/build-release.ps1 -FlutterPath flutter -OutputDir dist/local-build
```

## 不要提交

- 构建产物：`build/`、`target/`、`bin/`、`obj/`、`.dart_tool/`
- 测试诊断图：`FourFold/test/failures/`
- 运行结果与证据：`e2e/*/ui-results/`、`dist/`、`.task-artifacts/`
- 用户密码库、真实样本、密钥

以上路径已写入根 `.gitignore`。

## 许可

提交即表示同意以本仓库的 MIT 许可发布；新增第三方代码或二进制时，必须同步更新 `THIRD-PARTY-NOTICES.md`。
