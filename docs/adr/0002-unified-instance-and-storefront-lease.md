# 统一 Instance 实体与 PortBinding / WuYuanRule 分离模型

我们决定将波波云零登录自助开通的租户主机与控制台“算力实例”统一为单一领域实体 `Instance`，仅在由 Storefront 申请创建时附加 `StorefrontLease`（持有 `ownerToken`、审批状态流与入站安全组规则）；同时将宿主机回环映射 `PortBinding` 与公网隧道规则 `WuYuanRule` 拆分为两个独立但关联的模型。

- **Considered Options**: 为 Storefront 单独维护一张与控制台互不感知的实例表，以及将回环端口绑定直接合并进网关公网暴露表。前者会导致自助开通的主机无法在控制台中管理且端口/监控数据割裂，后者会导致实例开机后未「上线」公网的内部端口无法提前完成回环准备。
- **Consequences**: `Instance` 的创建/启停生命周期统一触发主动端口发现与 `PortBinding` 回环分配（含冲突端口自动偏移）；`StorefrontLease` 仅附加租户访问凭证与安全组规则，在 `Admin` 角色下按 `tenant_id` 实现一致隔离。
