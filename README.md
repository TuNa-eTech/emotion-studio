# Emotion Studio

App desktop làm video, viết bằng Rust. [fframes](https://github.com/dmtrKovalenko/fframes) lo phần dựng hình và xuất file, [Rune](https://github.com/anomalyco/rune) lo phần giao diện.

> **Đây là bản thử.** Mục đích là kiểm tra xem fframes và Rune có ghép được với nhau không. Hiện chỉ chạy trên macOS.

## Làm được gì

- Xem trước composition 1080p ngay trong cửa sổ, phát lặp.
- Kéo trên thước thời gian để tua.
- Kéo hoặc cắt clip trên timeline, hình xem trước cập nhật theo.

Chưa có: âm thanh, hoàn tác, lưu và mở dự án, nhập media, nút xuất video trong app. App luôn mở một dự án mẫu dài 10 giây.

## Cài đặt

Cần có [Rust qua rustup](https://rustup.rs) và các thư viện mà fframes dùng:

```sh
brew install pkg-config ffmpeg x264 x265 opus nasm ninja
```

Đúng phiên bản Rust sẽ được tự tải theo `rust-toolchain.toml`.

## Chạy

```sh
cargo run --release -p emotion-studio
```

Lần build đầu mất nhiều phút vì phải tải FFmpeg, Skia và build Rune. Thêm `-- --autoplay` để phát ngay khi mở.

| Phím | Tác dụng |
| --- | --- |
| `Space` | Phát hoặc dừng |
| `,` và `.` | Lùi hoặc tiến một khung hình |

## Đo tốc độ và xuất thử

```sh
cargo run --release -p emotion-render --example measure
```

Lệnh này đo thời gian vẽ khung hình, xuất dự án mẫu ra `out/demo.mp4`, rồi so hình xem trước với file vừa xuất.

Kết quả trên Apple M1, 1080p, 30 fps:

| Phép đo | Kết quả |
| --- | --- |
| Vẽ một khung hình | trung vị 2,7 ms, 95% dưới 4,1 ms |
| Tua nhảy | trung vị 2,7 ms, chậm nhất 4,4 ms |
| Xuất 300 khung hình | 1,8 giây |
| Xem trước so với file xuất | 13/13 khung hình lấy mẫu khớp số thứ tự |
| Phát 8 giây trong cửa sổ app | bỏ 0 đến 2 khung hình trên khoảng 240 |

Dòng cuối đo bằng `cargo run --release -p emotion-studio -- --playback-test`: app tự phát 8 giây, in kết quả rồi thoát.

## Cấu trúc

| Crate | Vai trò |
| --- | --- |
| `crates/project` | Dữ liệu dự án: track, clip, nội dung. Không phụ thuộc giao diện hay fframes. |
| `crates/render` | Vẽ dự án bằng fframes, cho cả xem trước và xuất file. |
| `crates/app` | Cửa sổ Rune: khung xem trước, thanh điều khiển, timeline. |

Chi tiết kiến trúc và các giới hạn của fframes, Rune nằm trong [CLAUDE.md](CLAUDE.md).

## Giấy phép bên thứ ba

Font DM Sans đi kèm dùng giấy phép [SIL Open Font License](crates/render/assets/DMSans-OFL.txt).
