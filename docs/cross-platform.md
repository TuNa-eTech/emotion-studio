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
| macOS x64, DMG | Mac Intel hỗ trợ Metal, macOS 13 trở lên | Chọn bản Intel, mở DMG và kéo Emotion Studio vào Applications. |
| Windows x64, EXE | Windows 10 1803 trở lên, DirectX 12 và Media Foundation | Đóng Studio, chạy tệp EXE và chọn **Install**. Giữ **Open Emotion Studio** và chọn **Done** để mở ngay. |
| Linux x64, TAR.GZ | Môi trường tương thích Ubuntu 24.04, X11 hoặc Wayland, Vulkan, ALSA, GStreamer cho nghe thử | Giải nén bằng `tar -xzf` rồi chạy `./emotion-studio` trong thư mục gói. |

Sau khi sao chép trên Mac, mở Emotion Studio trong Applications rồi đẩy ổ đĩa cài đặt ra. Nếu cập nhật từ bản trước, đóng ứng dụng trước khi kéo và chọn **Replace** khi Finder hỏi.

Từ 0.1.1, bộ cài Windows dùng [Inno Setup](https://jrsoftware.org/inno-setup). Ứng dụng nằm trong `%LOCALAPPDATA%\Programs\Emotion Studio` của tài khoản hiện tại, kèm FFmpeg và các DLL Visual C++ cần thiết. Mở lại từ Start, chạy bộ cài mới để cập nhật hoặc gỡ trong **Settings → Apps**. Bản ZIP 0.1.0 vẫn nằm ở chỗ đã giải nén. Sau khi cài hãy dùng lối tắt trong Start để mở phiên bản mới.

Bản thử chưa có chữ ký nhà phát hành hay công chứng Apple. Rune dùng chữ ký ad-hoc cho Mac. Hệ điều hành có thể cảnh báo khi mở. Kiểm tra tệp bằng SHA-256 trên GitHub Release hoặc API phiên bản trước khi chạy.

Mac dùng Metal và VideoToolbox để xuất H.264. Windows và Linux dùng Skia CPU để dựng khung hình và xuất MPEG-4 Part 2 với âm thanh AAC trong MP4. Các tiện ích phụ thuộc macOS như giọng hệ thống qua `say`, nhập từ Keychain và cài tự động runtime AI dành cho Mac chỉ có trên Mac.

## Kiểm tra và khôi phục

- Chạy **Actions → Release → Run workflow** trên nhánh để thử. `all` kiểm tra và đóng đủ bốn gói. `native` chỉ chạy bốn job đóng gói. Có thể chọn riêng từng kiến trúc. Riêng `v0.1.0`, DMG Intel được bổ sung sau khi công bố và có tệp `.sha256` riêng để giữ nguyên `SHA256SUMS` gốc.
- Khi đẩy tag, CI chạy bộ kiểm tra portable và Verify trên macOS song song với đóng gói. Windows và Linux kiểm tra video và âm thanh bằng FFmpeg. Các gói phải khởi chạy được lệnh `--version`.
- Trên Mac, CI mở DMG, kiểm tra bố cục Finder, liên kết Applications và bản sao ứng dụng sau khi tháo ổ đĩa. Trên Windows, CI cài, kiểm tra Start, chạy ứng dụng và lệnh của agent, cài lại rồi gỡ. Tệp thử của người dùng phải còn nguyên. Ảnh cửa sổ cài đặt được lưu riêng nếu runner chụp được.
- Sau khi mọi job đều đạt, workflow tải lên bản nháp GitHub Release, so sánh từng digest và `SHA256SUMS`, rồi công bố. Job cuối nhận token OIDC ngắn hạn cho `https://api.emotionstudio.dev/releases`. API nhập các tệp từ GitHub vào R2 và công bố cùng lúc trong CMS. Workflow tải lại từ CMS và so sánh từng byte qua SHA-256. Không đặt khóa CMS hoặc Cloudflare trong repo.
- Kiểm tra [phiên bản đã công bố](https://api.emotionstudio.dev/v1/apps/emotion-studio/releases/latest) và [trang tải](https://emotionstudio.dev/). Nếu GitHub hoặc CMS tạm lỗi, dùng **Re-run failed jobs**. Khi artifact đã hết hạn, chạy lại `all` trên chính tag. Workflow giữ nguyên các tệp đã công khai. CMS từ chối ghi đè hoặc tự công bố lại một phiên bản đã gỡ.
- Nếu cần thay mã nguồn hoặc gói đã phát hành, tạo tag mới. Có thể gỡ bản lỗi trong CMS. Quản lý trạng thái công khai của GitHub Release riêng trên GitHub.

## Cache cho bản phát hành

Các tag đọc được cache của nhánh mặc định. GitHub cô lập cache của từng tag. Vì thế chỉ `main` ghi cache phụ thuộc sau khi thành công. Các job tách theo kiến trúc, cấu hình Cargo, toolchain và thư viện. CLI Rune có cache riêng theo hệ điều hành, kiến trúc và revision. Mỗi lượt phát hành đều biên dịch mã ứng dụng với số phiên bản của tag, kiểm tra và đóng gói lại.

Sau khi công bố thành công, nếu thiếu cache chính xác, job `refresh` kích hoạt `warm` trên `main`. Workflow này chỉ biên dịch ở nơi thiếu cache, không đóng gói và không công bố. Không có lịch build định kỳ hoặc build native cho từng PR. Có thể chủ động chạy **Release → Run workflow → main → warm** trước đợt phát hành sau thời gian nghỉ dài hoặc thay đổi thư viện. GitHub có thể thu hồi cache theo hạn mức dung lượng và thời gian không sử dụng.

Xem thời gian biên dịch và trạng thái cache của từng nền tảng trong **Summary** của workflow. Cache khớp một phần vẫn có thể tiết kiệm thời gian nếu Cargo dùng lại được một số thư viện.
