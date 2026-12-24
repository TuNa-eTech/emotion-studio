# Cover và nội dung đăng

Người dùng làm ảnh cover, title và description cho video ngay trong panel xem trước, qua ba tab **Video · Cover · Post**. Cover và nội dung đăng thuộc về từng project.

**Trạng thái** — Xong bước 1, phần dữ liệu. Chưa có giao diện, chưa vẽ được cover và agent chưa có skill riêng.

- Mức rủi ro L4 vì đổi định dạng `project.json`. Quy tắc liên quan: TL-01, TL-03, PRJ-01, PUB-01, PUB-02.
- Giữ nguyên: timeline, tên project, cách dựng và xuất video.

## Quyết định đã duyệt

| Câu hỏi | Chọn |
| --- | --- |
| Title và description theo từng nền tảng? | Dùng chung một bộ. Giao diện đếm ký tự theo nền tảng, tài liệu không giới hạn độ dài. |
| Tạo ảnh cover bằng AI? | Chưa làm. Cover ghép từ khung hình của video và các lớp. |
| Sửa video thì cover có đổi theo? | Có. Cover chỉ lưu số khung hình, không lưu bản chụp. |
| Agent có được hướng dẫn riêng? | Có, một skill `social-post` cho cả cover và nội dung đăng. |

## Dữ liệu

`Project` có thêm `cover` và `post`, xem [publishing.rs](../../crates/project/src/publishing.rs). Định dạng cho agent nằm trong [project-format.md](../../crates/library/project-template/project-format.md).

- Lớp của cover đứng yên nên chỉ nhận `Text`, `Rect`, `Glow` và `Image`.
- Đổi tỷ lệ khung hình thì các lớp giữ khoảng cách tới tâm, giống clip.
- Xóa file media thì các lớp dùng file đó mất theo, trong cùng một bước hoàn tác.
- Video ngắn lại thì giữ số khung hình đã chọn. Khi vẽ, khung quá cuối video nghĩa là khung cuối.

## Tiêu chí chấp nhận

| Khi có | Và | Thì | Bằng chứng |
| --- | --- | --- | --- |
| Project bất kỳ | Đặt cover và nội dung đăng rồi hoàn tác | Project trở lại như cũ, clip và tên project không đổi | `a_cover_and_a_post_are_set_undone_and_leave_the_video_alone` |
| Lớp trùng id, thiếu file, sai font hoặc là âm thanh | Đặt cover hoặc mở file | Từ chối cả cover, tài liệu không đổi | `a_cover_that_cannot_be_drawn_is_refused_whole` |
| Agent ghi sai màu, cỡ, khung hình hoặc title nhiều dòng | Soát tài liệu | Báo đúng lớp bị sai | `a_cover_and_a_post_may_be_written_and_mistakes_name_their_layer` |
| Project phiên bản 1–4 | Mở, sao chép hoặc nhập | Mở được, chưa có cover. Bản sao giữ cover và nội dung đăng | `older_documents_open_without_a_cover_and_copies_keep_theirs` |

## Tương thích và khôi phục

`VERSION` lên 5, vì app cũ bỏ mất hai trường mới khi lưu. App cũ báo project mới hơn và không mở. Project phiên bản 1–4 được nâng khi lưu lần sau. Cách ghi file an toàn không đổi.

## Các bước tiếp theo

2. Tab và trang Post: mỗi phiên gõ là một bước hoàn tác, khóa khi agent đang làm, đếm ký tự, nút copy.
3. Tab Cover: chọn khung hình, chỉnh lớp trên ảnh. Mục Media phải tính cả file chỉ dùng trong cover khi hiện số lần dùng và khi hỏi trước lúc xóa, hiện `uses()` chỉ đếm clip.
4. Xuất cover PNG và JPG, ảnh thu nhỏ của project dùng cover.
5. Skill `social-post`, ability `#Cover` và `#Post`, lệnh `studio cover`.

## Review

Test hiện chạy trên Linux. Test của `crates/app`, `crates/render`, golden render và kịch bản Rune cần macOS, chưa chạy cho bước này. Chưa có review độc lập.
