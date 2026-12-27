# Phát hành Emotion Studio

Chọn commit đã vào `main` và số phiên bản chưa dùng. Có thể viết ghi chú ở `docs/releases/vX.Y.Z.md` trước khi merge. Ví dụ với phiên bản đầu tiên

```sh
git fetch origin main --tags
git tag -a v0.1.0 origin/main -m "Emotion Studio 0.1.0"
git push origin refs/tags/v0.1.0
```

Tag có ba số nguyên, không thêm hậu tố. Workflow ghi số từ tag vào phiên bản Cargo trong checkout tạm, giữ nguyên tệp trong nhánh. Chỉ nhánh đã hợp nhất vào lịch sử của `main` mới đủ điều kiện. Mỗi tag chỉ dùng cho một bản phát hành.

| Gói | Yêu cầu | Cách mở |
| --- | --- | --- |
| macOS ARM64, DMG | Apple Silicon, macOS 13 trở lên | Mở DMG và kéo Emotion Studio vào Applications. |
| Windows x64, ZIP | Windows 10 1803 trở lên, DirectX 12, Media Foundation và Visual C++ runtime x64 | Giải nén cả thư mục. Giữ các DLL FFmpeg bên cạnh `emotion-studio.exe`. |
| Linux x64, TAR.GZ | Môi trường tương thích Ubuntu 24.04, X11 hoặc Wayland, Vulkan, ALSA, GStreamer cho nghe thử | Giải nén bằng `tar -xzf` rồi chạy `./emotion-studio` trong thư mục gói. |

Bản thử chưa có chữ ký nhà phát hành hay công chứng Apple. Rune dùng chữ ký ad-hoc cho Mac. Hệ điều hành có thể cảnh báo khi mở. Kiểm tra tệp bằng SHA-256 trên GitHub Release hoặc API phiên bản trước khi chạy.

Mac dùng Metal và VideoToolbox để xuất H.264. Windows và Linux dùng Skia CPU để dựng khung hình và xuất MPEG-4 Part 2 với âm thanh AAC trong MP4. Các tiện ích phụ thuộc macOS như giọng hệ thống qua `say`, nhập từ Keychain và cài tự động runtime AI dành cho Mac chỉ có trên Mac.

## Kiểm tra và khôi phục

- Chạy **Actions → Release → Run workflow** trên nhánh để thử. `all` kiểm tra và đóng gói đủ ba hệ. `native` chỉ chạy ba job đóng gói. Có thể chọn riêng từng hệ điều hành. Workflow trên nhánh chỉ lưu artifact.
- Khi đẩy tag, CI chạy bộ kiểm tra portable và Verify trên macOS song song với đóng gói. Windows và Linux kiểm tra video và âm thanh bằng FFmpeg. Các gói phải khởi chạy được lệnh `--version`.
- Sau khi mọi job đều đạt, workflow tải lên bản nháp GitHub Release, so sánh từng digest và `SHA256SUMS`, rồi công bố. Job cuối nhận token OIDC ngắn hạn cho `https://api.emotionstudio.dev/releases`. API nhập các tệp từ GitHub vào R2 và công bố cùng lúc trong CMS. Workflow tải lại từ CMS và so sánh từng byte qua SHA-256. Không đặt khóa CMS hoặc Cloudflare trong repo.
- Kiểm tra [phiên bản đã công bố](https://api.emotionstudio.dev/v1/apps/emotion-studio/releases/latest) và [trang tải](https://emotionstudio.dev/). Nếu GitHub hoặc CMS tạm lỗi, dùng **Re-run failed jobs**. Khi artifact đã hết hạn, chạy lại `all` trên chính tag. Workflow giữ nguyên các tệp đã công khai. CMS từ chối ghi đè hoặc tự công bố lại một phiên bản đã gỡ.
- Nếu cần thay mã nguồn hoặc gói đã phát hành, tạo tag mới. Có thể gỡ bản lỗi trong CMS. Quản lý trạng thái công khai của GitHub Release riêng trên GitHub.
