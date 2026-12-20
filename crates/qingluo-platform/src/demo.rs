use crate::mock::MockPlatform;

/// Offline demo platform: a scripted fake "微信 · 文件传输助手" app, no real input.
pub fn demo_platform() -> MockPlatform {
    MockPlatform::demo()
}
