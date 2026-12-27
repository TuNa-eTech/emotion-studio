# Thử engine cảnh Rust trên Mac

Bộ thử này trả lời các câu hỏi còn mở của [spec dự án fframes](../../docs/specs/fframes-projects.md). Nó nằm ngoài workspace của app và không đi vào bản phát hành.

Mỗi lần chạy, bộ thử build engine một lần, gom engine cùng `rustc` thành một gói như app sẽ mang theo, rồi chỉ dùng gói đó để biên dịch dự án mẫu trong `film/`.

## Chạy

Cần một máy Mac đã build được Emotion Studio. Máy vẫn có Xcode, bộ thử tự chặn Xcode ở bước cần kiểm tra. Chừa khoảng 5 GB trống.

```bash
cd spikes/scene-engine
```

```bash
cargo run --release -p runner
```

Lần đầu phải build fframes, Skia và FFmpeg nên mất vài phút. Khi macOS hỏi quyền cho **Scene spike** đọc thư mục chứa mã nguồn, chọn **Allow**. Kết quả nằm trong `out/report.md`, không chứa tên người dùng hay đường dẫn trong thư mục nhà. Nếu MAC-2 hỏng, gửi kèm `out/work/denials.txt` sau khi đọc lại: tệp này là nhật ký hệ thống nên có thể chứa đường dẫn trên máy.

Chạy lại mà không build engine:

```bash
cargo run --release -p runner -- --reuse
```

## Các phép thử

| Mã | Câu hỏi | Đạt khi |
| --- | --- | --- |
| MAC-1 | Có biên dịch được khi máy không có Xcode? | `rustc` và `rust-lld` trong gói biên dịch xong, chương trình chạy và vẽ được, trong khi sandbox chặn Xcode và Command Line Tools. |
| MAC-2 | Có dùng được GPU trong sandbox? | Hình giống lúc không có sandbox, xuất được H.264 bằng VideoToolbox. Đọc và ghi ngoài dự án, mạng và chạy lệnh đều bị từ chối. Bộ thử xác nhận trước rằng khi không có sandbox thì cả bốn việc này làm được. |
| MAC-3 | App ký ad-hoc có làm được không? | Một `.app` thật, mở qua `open`, tự biên dịch và chạy dự án. |
| MAC-4 | App đã notarize có làm được không? | Như MAC-3, với Developer ID, hardened runtime và dấu quarantine. |
| MAC-5 | Xem trước có đủ nhanh? | 95% khung 1080p xong trong 33,3 ms, tính cả ghi điểm ảnh ra vùng nhớ chung. |
| ALL-1 | Sửa cảnh có nhanh không? | Năm lần sửa liên tiếp, lần chậm nhất không quá 1 giây. |
| ALL-2 | Sửa timeline có phải biên dịch không? | Màu của cảnh đổi, chương trình giữ nguyên. |
| ALL-3 | Lỗi code có chỉ đúng chỗ không? | Báo đúng tệp và dòng. |
| ALL-4 | Cảnh hỏng có kéo app theo không? | Panic chỉ làm dừng tiến trình của dự án. Cảnh treo bị dừng sau 1 giây im lặng. |

`SKIP` nghĩa là chưa biết, không phải đạt. Khi MAC-1 hoặc MAC-2 hỏng, các phép thử sau tiếp tục với phương án dự phòng (linker của Xcode hoặc không sandbox) để một câu trả lời xấu không che các câu còn lại. Báo cáo ghi linker đã dùng.

## MAC-4 với Developer ID

Bước này tùy chọn. Nó cần chứng chỉ **Developer ID Application** trong Keychain và gửi app thử cho Apple kiểm tra. Lưu thông tin đăng nhập vào Keychain bằng `xcrun notarytool store-credentials` trước, không ghi mật khẩu vào lệnh hay tệp.

```bash
SPIKE_SIGN_IDENTITY="Developer ID Application: …" SPIKE_NOTARY_PROFILE="tên-profile" cargo run --release -p runner -- --reuse
```

Bỏ `SPIKE_NOTARY_PROFILE` để chỉ thử chữ ký và hardened runtime. Khi đó MAC-4 vẫn ghi `SKIP`.

## Trên Linux

Bộ thử cũng chạy trên Linux để kiểm tra phần chung. Các phép MAC ghi `SKIP`: Linux vẽ bằng CPU, xuất MPEG-4 và liên kết bằng `cc`. Trên Ubuntu cần `clang`, `libclang-dev` và `nasm`.

```bash
cargo test -p runner
```
