# Brand kits · Từ video đã duyệt đến video tiếp theo

**Đề xuất sản phẩm và kế hoạch triển khai · 23/12/2026 · Emotion Studio cho macOS**

**Brand Kit là bộ nhận diện dùng lại được khi dựng video.** Người dùng lưu tài sản đã duyệt, cách sử dụng từng tài sản và các ngoại lệ. Studio dùng thông tin đó để đề xuất, áp dụng và kiểm tra thay đổi trên video cụ thể.

**Bản thử đầu tiên** dành cho người dựng nhiều video cho cùng một kênh hoặc khách hàng. Họ chọn logo và một dòng phụ đề đã duyệt ở video A, lưu thành kit, rồi áp dụng đúng các phần cần dùng ở video B. Chat giúp xử lý yêu cầu nhiều bước và ngoại lệ. Người dùng luôn có thể làm trực tiếp trên giao diện.

**Thước đo chính** — Video thứ hai đạt yêu cầu nhận diện nhanh hơn bao nhiêu, tính cả thời gian kiểm tra và sửa sai? Nếu người dùng chỉ tạo kit rồi bỏ đó, tính năng chưa tạo ra giá trị lặp lại.

**Trạng thái triển khai** — Đã tích hợp chức năng của các mốc 1–4 và các nhánh cục bộ của mốc 5–6 vào ứng dụng. Xem [hướng dẫn sử dụng](../../README.md#brand-kits). Các ví dụ hội thoại, tiêu chí pilot và các nhánh có điều kiện còn lại là đề xuất. Chưa phỏng vấn người dùng Emotion Studio hoặc đo mức tiết kiệm thực tế.

| Mốc | Đã có trong bản thử |
| --- | --- |
| 1 | [Thư viện](../../crates/library/src/brand.rs) và [trang Brand kits](../../crates/app/src/ui/brand.rs) lưu bản nháp, PNG, màu, kiểu chữ, nhóm tự đặt, điều kiện và phiên bản. |
| 2 | [Editor](../../crates/app/src/brand_edit.rs) lấy thuộc tính từ selection, áp dụng phiên bản đã lưu, xem khung trước/sau và hoàn tác. [Bộ điều phối](../../crates/app/src/brand.rs) xử lý phạm vi, ghim và điều kiện. |
| 3 | [Chat](../../crates/app/src/brand_chat.rs) dùng Emotion, Claude hoặc Codex ở chế độ văn bản. Có duyệt riêng cho mỗi lượt, sửa nháp từng phần và đề xuất thay đổi video qua Review. |
| 4 | Kiểm tra thuộc tính đã chọn trên chữ và logo PNG, ngoại lệ theo dự án và phiên bản, sửa có chọn lọc. [Kịch bản Rune](../../tests/ui/README.md) dùng thư viện tạm và CLI mô phỏng. Thử nghiệm có người tham gia ở mục 7 chưa chạy. |
| 5 | Font TTF/OTF riêng, kiểm tra glyph và cách viết, lịch sử, nơi ghim, nâng bản theo dự án và [biến thể](../../crates/library/src/brand/variants.rs). Mỗi biến thể giữ bản đầy đủ để tiếp tục hoạt động khi kit gốc bị xóa. Tính khác biệt theo trường khi đồng bộ và cho duyệt xung đột trước khi ghi. |
| 6 | [Nguồn màu](../../crates/app/src/brand_sources.rs) từ HTTPS, PDF và video có bước duyệt. [Gói JSON](../../crates/library/src/brand/package.rs) để bàn giao cục bộ. Chat hỗ trợ lệnh quản lý và đề xuất sửa nháp. |

**Giới hạn hiện tại.** Chỉ kiểm tra chữ chỉnh sửa được và logo PNG trên timeline. Nguồn ngoài cho mẫu màu, chưa nhận diện logo trong video, OCR tài liệu hoặc xác nhận chính xác nhận diện. Chưa xác minh mọi hệ chữ, tài khoản AI thật hay nhu cầu qua pilot. Hành động lưu sẵn, đồng thương hiệu, nhạc hiệu, chọn kit từ Home, phân quyền nhóm và cloud vẫn chờ bằng chứng nhu cầu.

## 1. Từ video ngang đã duyệt đến clip dọc mới

Một editor vừa giao video ngang cho **Mây Coffee**. Hôm nay họ dựng clip dọc, đã căn phụ đề để tránh che tay pha cà phê. Một dòng tên nhà tài trợ nằm trên track khóa.

1. Trong video đã giao, chọn logo và một dòng phụ đề, mở **⌘K → Save to brand kit**. Studio lấy bản sao logo, màu, cỡ chữ và gợi ý lưu vị trí riêng. Người dùng xác nhận vai trò từng mục. Lời thoại và thời gian của dòng mẫu không đi vào kit.
2. Trong **Brand kits → Mây Coffee → Chat**, người dùng nhắn “Tạo bộ cho video dọc. Giữ màu chữ này. Logo đặt trên trái. Đừng đổi vị trí phụ đề trừ khi mình yêu cầu.” Agent đề xuất phiên bản nháp, chỉ ra mục nào lấy từ video, mục nào suy ra từ yêu cầu. Người dùng xem thử, sửa hoặc bỏ từng phần rồi **Save version**.
3. Trong video B, chọn các dòng phụ đề và khoảng cần gắn logo, chọn **@Mây Coffee · v3** rồi nhắn “Đặt logo trong đoạn này, áp kiểu phụ đề nhưng giữ chỗ tôi đã căn. Bỏ qua phần nhà tài trợ.” Có thể chọn trực tiếp **Apply brand** để làm cùng việc.
4. **Review** hiển thị khung trước/sau tại vị trí sẽ đổi. Ví dụ có 12 dòng đổi màu và cỡ, một logo được thêm, một dòng bị bỏ qua do khóa. Mục **Position** đang tắt. Bấm một dòng để đến đúng mốc, bỏ chọn hoặc sửa phạm vi rồi **Apply**. Một lần **⌘Z** khôi phục cả lượt.
5. Trước khi giao, **Check brand** chỉ ra các sai lệch có thể đo trên phạm vi đã xác nhận. Mỗi dòng có bằng chứng, mốc thời gian và lựa chọn sửa hoặc giữ ngoại lệ. Khi có v4, video B vẫn dùng v3 cho tới khi người dùng xem và chọn cập nhật.

Số lượng trong ví dụ chỉ minh họa giao diện. Điểm cần chứng minh là người dựng giữ được công việc đã làm tay và không phải mở lại video cũ để tìm một mã màu.

### Phân biệt với những gì đã có

| Thành phần | Câu hỏi của người dùng | Ví dụ |
| --- | --- | --- |
| Media Library | Tôi lấy file nào? | Ba file logo do khách gửi, video quay quán và bản thu âm. |
| Brand Kit | Tài sản nào đã duyệt, dùng ở đâu và phải giữ gì? | Logo trắng cho nền tối, màu tiêu đề, kiểu phụ đề dọc, tên sản phẩm phải giữ nguyên. |
| Creative DNA | Video nên kể chuyện thế nào? | Mở bằng âm thanh pha cà phê, giữ cảnh rót đủ lâu để thấy lớp bọt. |
| Project | Lần này dùng phần nào và ngoại lệ ở đâu? | Ghim Mây Coffee v3, giữ nguyên chữ của nhà tài trợ từ giây 8 đến 11. |

Một kit có thể đi cùng nhiều DNA và ngược lại. Kit không bắt buộc có DNA. Nhân vật, cảnh dựng và toàn bộ tư liệu dài tập vẫn thuộc thư viện hoặc dự án. Kit có thể trỏ tới bản nhận diện đã chọn của nhân vật đó.

## 2. Căn cứ ưu tiên

Nghiên cứu thứ cấp gồm phản hồi công khai của người dựng, khảo sát do nhà cung cấp công bố và đối chiếu tài liệu sản phẩm. Các phản hồi phản ánh trải nghiệm tại thời điểm viết. Chúng cho thấy tình huống và cách người dùng xoay xở, không cho biết tỷ lệ gặp vấn đề trong thị trường toàn cầu.

| Tín hiệu có thể kiểm tra | Quyết định và điều cần thử |
| --- | --- |
| Một [editor làm quảng cáo truyền hình](https://community.adobe.com/feature-requests-730/add-a-closed-captions-preferences-pane-to-premiere-pro-preferences-1327295) phải thiết lập lại phụ đề theo từng dự án. Một [người dùng Premiere Elements viết bằng tiếng Nhật](https://community.adobe.com/%E8%B3%AA%E5%95%8F-297/%E3%83%86%E3%82%AD%E3%82%B9%E3%83%88%E3%81%AE%E3%82%B9%E3%82%BF%E3%82%A4%E3%83%AB%E3%81%AB%E3%81%A4%E3%81%84%E3%81%A6-355161) đã lưu kiểu chữ nhưng không tìm thấy ở dự án khác. | Cho lưu ngay từ timeline và tìm lại khi chọn chữ ở dự án khác. Đo số lần cần quay về video cũ. Bản thử chỉ xử lý lớp chữ trong video, chưa xử lý chuẩn phụ đề truyền hình. |
| [Editor muốn lưu vị trí tránh giao diện TikTok](https://community.adobe.com/questions-729/text-styles-lose-their-position-setting-when-saved-to-local-styles-1419608). [Editor khác muốn đổi kiểu mà không đẩy chữ lên giữa](https://community.adobe.com/feature-requests-730/premiere-pro-2025-text-adjustment-issues-and-feature-requests-1327909). | Tách màu và cỡ khỏi vị trí. Mặc định giữ tọa độ hiện có. Cho phép chọn lưu và áp dụng vị trí theo định dạng. |
| [Người dùng Descript quản lý nhiều website, show và khách hàng](https://feedback.descript.com/feature-requests/p/default-brand-colours) cần chuyển giữa các bộ màu. | Nhiều kit độc lập ngay từ đầu. Luôn cho thấy khách hàng, tên kit và phiên bản trước khi áp dụng. Thử hai khách có file cùng tên. |
| [Phản hồi về Underlord năm 2025](https://feedback.descript.com/feature-requests/p/problems-with-new-underlord-ai-features) mô tả agent ghi đè bố cục đã chỉnh và yêu cầu tự động hóa nhiều bước. | So sánh chat với thao tác trực tiếp. Agent phải tham chiếu đúng mục người dùng tạo, nêu ngoại lệ, đưa ra thay đổi có thể duyệt và báo kết quả thực của app. |
| [Editor marketing phim](https://community.adobe.com/feature-requests-603/import-premiere-text-styles-in-adobe-cc-library-1218888) mô tả bốn tỷ lệ khung hình cho mỗi ngôn ngữ. [Người dùng Descript](https://feedback.descript.com/feature-requests/p/list-of-words-phrases-to-not-translate) cần bảo vệ tên thương hiệu trùng từ thông dụng khi dịch. | Tách thị trường, ngôn ngữ và tỷ lệ. Giữ một bản gốc, chỉ lưu phần khác biệt. Kiểm tra riêng các tên có quy tắc giữ nguyên. |
| [Wistia, AI Video Marketing Trends 2026, tr. 22 và phương pháp](https://files.wistia.com/docs/Wistia_AI_Video_Marketing_Trends_for_2026.pdf#page=22) khảo sát 503 người làm marketing video. 37% ghi nhận làm nhiều phiên bản của cùng video nhanh hơn khi dùng AI. | Thử tác vụ tạo biến thể ở video thứ hai. 37% là tỷ lệ người trả lời, không phải mức giảm thời gian hay tỷ lệ muốn mua Brand Kit. |
| [Canto và Ascend2, 2026](https://www.canto.com/press-releases/cantos-state-of-digital-content-report-new-research-reveals-key-digital-content-trends-for-2026/) khảo sát 434 người làm nội dung tại Mỹ và Anh. 35% rất tự tin nhân viên luôn dùng đúng bản tài sản đã duyệt mới nhất. | Cho thấy bản đã ghim, bản mới và các khác biệt. Phân biệt “đúng bản khách duyệt cho dự án này” với “bản mới nhất”. Khảo sát rộng hơn ngành video. |

**Đối chiếu thị trường.** [Clipchamp](https://support.microsoft.com/en-us/clipchamp/how-to-use-the-brand-kit-tool-in-clipchamp) có bộ nhận diện, đưa tài sản vào dự án dưới dạng bản sao và yêu cầu thay thủ công khi logo thay đổi. [Adobe Express](https://helpx.adobe.com/express/mobile/brand-libraries-projects/create-brands.html) hỗ trợ trích xuất từ ảnh và chỉnh lại. [Descript](https://help.descript.com/templates-and-presets/overview) đã có AI tạo bộ bố cục chỉnh sửa được, phân vai media và giữ lớp khóa. Vì vậy cần kiểm chứng lợi ích của việc **chuyển đúng phần đã duyệt sang bản dựng mới, biết chính xác phần nào bị đổi và giữ được ngoại lệ**. Chỉ thêm ô chat hay bộ sưu tập logo chưa đủ để chứng minh lợi ích đó.

### Người dùng ưu tiên

| Nhóm theo công việc | Việc có giá trị nhất | Ưu tiên |
| --- | --- | --- |
| Creator làm series, editor làm video định kỳ cho doanh nghiệp nhỏ | Giữ được nhận diện mà không cần hiểu guideline hay có website. | P0. Bắt đầu từ video đã duyệt, dùng lại ngoại tuyến. |
| Freelancer và agency nhỏ | Đổi khách liên tục, bàn giao đúng logo và kiểu chữ, sửa đồng loạt trong phạm vi đã chọn. | P0. Nhiều kit, bản ghim, xem trước, ngoại lệ và hoàn tác. |
| Đội làm nội dung đa thị trường | Sửa một quy chuẩn trên nhiều bản dọc, ngang, ngôn ngữ mà không mất điều chỉnh địa phương. | P1. Thử ngay từ đợt nghiên cứu đầu, đầu tư công cụ biến thể theo kết quả. |
| Đội cần phê duyệt liên phòng ban, quản trị quyền tập trung | Chia sẻ, phân quyền, hết hạn tài sản và theo dõi bàn giao. | P2. Xác minh quy trình duyệt và nhu cầu cộng tác trước khi xây dịch vụ. |

## 3. Trải nghiệm và phạm vi tự động hóa

### Các điểm vào

| Màn hình | Thao tác |
| --- | --- |
| Sidebar → **Brand kits** | **From project**, **Add files**, **Start with chat**, **Start empty**. Có thể bắt đầu bằng một màu hoặc một logo. Tìm kiếm theo tên, khách, thẻ, vai trò và ngôn ngữ. Hiện bản đang dùng và nháp chưa lưu thành phiên bản. |
| Chi tiết kit | Các nhóm do người dùng đặt tên, ảnh thu nhỏ, nguồn và trạng thái. Chọn mục để chỉnh tay hoặc mở **Chat** cạnh nội dung. **Try on a frame** thử trên khung được chọn hoặc nền mẫu. **Review → Save version** để dùng lại. |
| Editor → chọn clip → **Save to brand kit** | Xem các thuộc tính và file được lưu. Cho thêm vào kit có sẵn hoặc tạo mới. Không mang theo kịch bản, đường dẫn máy hoặc dự án khác. |
| Editor → **Apply brand** hoặc Chat → **@** | Tìm kit theo tên, xem phiên bản, chọn **Use once** hoặc **Use for this project**. Ghim chỉ đặt ngữ cảnh cho lần dùng sau. Thay đổi video luôn có bước riêng. Tách mục **Brand kits** khỏi **Scenes**, giữ các tham chiếu cũ. |
| Editor → **Check brand** | Chọn selection, track hoặc đoạn thời gian. Xem sai lệch theo mốc, mở frame, chọn **Fix selected** hoặc **Keep for this project**. Không chặn xuất vì nhận xét định tính. |
| Home và **History** ở P1 | Chọn kit cùng DNA trước khi tạo dự án. Xem nơi đang dùng, so hai phiên bản, đề xuất cập nhật dự án đang mở hoặc tách biến thể. |

Không ép qua wizard. Dùng thành phần Rune hiện có, biểu tượng Phosphor và nhãn tiếng Anh dạng câu. Ở 860 × 560 chuyển giữa **Kit**, **Chat**, **Review** trên cùng vùng thay vì ép ba cột. Giữ nháp, vùng chọn, vị trí cuộn và đưa focus về đúng mục khi đóng. Nút duyệt đến được bằng bàn phím.

### Hai nơi chat, hai phạm vi rõ ràng

| Yêu cầu mẫu | Agent đề xuất | Studio thực hiện sau khi duyệt |
| --- | --- | --- |
| Trong kit · “Từ các file tôi chọn, gom hai logo trùng, tạo nhóm dấu rang xay và ghi khi nào dùng.” | Dùng ID, nhãn, kích thước và kết quả đối chiếu nội dung do app cung cấp. Hỏi nếu chưa biết logo nào đã được khách duyệt. | Đặt tên, gom tham chiếu trùng và thêm điều kiện vào nháp. Giữ file gốc. |
| Trong kit · “Khách đổi xanh chủ đạo, giữ nguyên màu chữ phụ đề.” | Liệt kê mục liên kết với màu đó và mục có giá trị riêng. Trình bày trước/sau, đề nghị tách ngoại lệ phụ đề. | Tạo nháp tiếp theo. Dự án đã ghim giữ bản cũ. |
| Trong Editor · “Dùng @Mây Coffee cho 12 dòng này, thêm logo từ giây 2 đến 8, giữ nguyên vị trí chữ.” | Chọn vai trò, phạm vi và trường cần đổi trong danh sách được phép. | App tính tọa độ và frame, kiểm tra khóa, vẽ thử và áp dụng một lượt. |
| Trong Editor · “Kiểm tra bản giao tiếng Nhật, chỉ báo lỗi.” | Giải thích sai lệch đo được và đánh dấu phần cần người xem. | Mở danh sách có mốc. Không sửa timeline. Kiểm tra tên theo bản dịch duyệt khi tính năng thuật ngữ đã có. |

- Gõ tự nhiên là luồng chính. `#` chỉ gợi ý mục tiêu như **Organize kit**, **Apply brand**, **Check brand**, lọc theo nơi đang làm. `@` chọn nguồn, mục hoặc kit có phiên bản. `/tools` dành cho thao tác tay. Không cần chọn tên công cụ hay nhà cung cấp để làm từng bước.
- Hỏi một câu khi giá trị thiếu làm thay đổi kết quả đáng kể, ví dụ “Hai logo đều khớp nền tối. Dùng bản nào cho chiến dịch này?” Khi đã đủ căn cứ, đưa thẳng bản xem trước. Luôn cho biết lý do chọn và bỏ qua.
- Màu thống kê từ ảnh chỉ là gợi ý. Agent văn bản không tự nhận đã xem hình. Không gán nhãn “đã duyệt” cho file dựa vào tên `final.png`. Một nhận xét như “trông cao cấp hơn” cần người xem. **Checked**, **Needs review**, **Unsupported** phải tách biệt.
- Khi không có agent, tạo kit, lưu từ lựa chọn, áp dụng, kiểm tra thuộc tính và hoàn tác đều dùng được trên máy. Một thao tác nhanh như chọn màu luôn có đường trực tiếp.

### Khi người dùng chưa có bộ nhận diện

Ví dụ hội thoại trong **Brand kits → Start with chat** cho một giáo viên dạy ngoại ngữ. Đây là tình huống thiết kế để thử với người dùng.

> **Người dùng** — Tôi làm video dạy tiếng Anh cho người Nhật. Mỗi bài có từ mới, cách đọc và câu ví dụ. Tôi chỉ có một màu xanh của lớp.
>
> **Agent** — Tôi có thể tạo ba kiểu chữ và giữ màu xanh cho từ mới. Bạn muốn phân biệt các phần bằng màu hay cỡ chữ?
>
> **Người dùng** — Cỡ chữ. Thêm nhóm “Dễ nhầm” chỉ cho bài luyện thi. Đừng đổi tên khóa học Quick Step khi dịch.
>
> **Agent** — Tôi đã chuẩn bị ba kiểu chữ, nhóm “Dễ nhầm” với điều kiện bài luyện thi và ghi chú giữ nguyên Quick Step. Bạn có thể thử trên bài thường và bài luyện thi. Chữ tiếng Nhật cần kiểm tra font trước khi dùng.

Studio cho xem song song hai tình huống, chỉ rõ nhóm nào xuất hiện và tại sao. Người dùng có thể lưu một kiểu chữ trước, đổi tên nhóm hoặc tiếp tục hội thoại. Không cần tạo logo giả hay chọn ngành có sẵn. Chưa hỗ trợ hệ chữ nào thì chỉ cho duyệt cấu trúc và nội dung của phần đó, không trình bày như một khung hình đã dựng thành công.

**Tự động hóa việc lặp lại ở P1.** Nếu người dùng thường xuyên yêu cầu cùng chuỗi thao tác, cho lưu kết quả đã duyệt bằng **Save as action** trong kit. Ví dụ “Chuẩn bị bản dọc” nhận đoạn được chọn và ngôn ngữ, chọn logo phù hợp, áp kiểu chữ, giữ vị trí riêng và chạy kiểm tra. Tận dụng [workflow](../../crates/app/src/workflow.rs) cho các bước được app hỗ trợ cùng tham số cần hỏi. Không lưu ID clip của video mẫu hay quyền thực thi. Lần sau chỉ cần chọn hành động và duyệt phần khác biệt. So sánh số bước và thời gian với việc nhắn lại trước khi mở rộng sang tự chạy theo sự kiện.

## 4. Mở rộng theo nhu cầu và kiểm soát kết quả

**Bắt đầu nhỏ.** Một mục có ID ổn định, tên do người dùng đặt, vai trò, dữ liệu, nguồn và trạng thái duyệt. Có thể thêm nhóm, thẻ, thuộc tính và điều kiện tùy ý. Gợi ý “Logos”, “Colors”, “Text styles” chỉ xuất hiện khi hữu ích. Không bắt điền đủ các nhóm. Một trường mới dùng được ngay để lọc, chú thích hoặc làm ngữ cảnh cho agent. Chỉ trường có bộ xử lý đã kiểm thử mới được tự động sửa video.

| Nhu cầu | Cách mô tả trong cùng mô hình | Giới hạn thực thi |
| --- | --- | --- |
| Creator chỉ có một logo | Ảnh PNG đã chọn, vai trò “Dấu góc”, neo trên trái, khoảng cách theo tỷ lệ. | P0 áp ảnh vào đoạn người dùng xác nhận, giữ tỷ lệ gốc. |
| Kênh nấu ăn | Nhóm “Thẻ nguyên liệu”, kiểu chữ cho tên món, điều kiện tự đặt `dish=sauce`. | P0 áp màu và cỡ vào chữ đã chọn. Bố cục cảnh có thể chỉnh sửa là việc riêng. |
| Đại lý làm chiến dịch chung | Mục “Logo đối tác”, điều kiện `campaign=summer`, thời hạn và ghi chú duyệt. | P0 chọn đối tác trong cùng kit. P1 kết hợp nhiều kit có chủ đích, chỉ rõ thương hiệu chính và phạm vi của đối tác. |
| Podcast nhiều ngôn ngữ | Tên giữ nguyên, cách đọc đã duyệt, nhạc hiệu và vai trò người nói. | P0 lưu ghi chú. P1 kiểm tra thuật ngữ và chèn âm thanh có sẵn. Tạo giọng hoặc dịch là tác vụ riêng, không tự phát sinh phí. |

### Chọn đúng biến thể

- Dữ kiện có thể tới từ dự án (tỷ lệ khung, FPS), người dùng (ngôn ngữ video, thị trường, nền, kênh, chiến dịch) hoặc nhãn riêng. Không suy thị trường từ ngôn ngữ chat. Dùng thẻ BCP 47 khi biết ngôn ngữ. Cho phép nhiều ngôn ngữ trong một video.
- Khớp theo vai trò và điều kiện. Thiếu dữ kiện thì nêu mục thiếu, tránh đoán. Với lựa chọn mềm, ưu tiên yêu cầu một lượt, ngoại lệ dự án, biến thể, rồi bản gốc. Hai giá trị ngang ưu tiên cùng khớp cần người dùng chọn. Khóa, quyền và ràng buộc bắt buộc vẫn giữ hiệu lực. Nếu DNA yêu cầu màu đỏ và kit bắt buộc màu trắng cho cùng tiêu đề, hiển thị cả hai nguồn và yêu cầu giải quyết mục đó trước khi áp dụng.
- P0 hỗ trợ điều kiện đơn giản theo cặp khóa và giá trị, dùng một bộ giải điều kiện cho cả xem thử, chat và áp dụng. P1 cho biến thể ghim bản gốc cụ thể, tính phần khác biệt khi cập nhật, chặn vòng kế thừa. Khi nâng bản, so sánh bản gốc cũ, bản gốc mới và chỉnh sửa địa phương. Bảo toàn phần đã sửa riêng, cho duyệt từng xung đột.
- Ví dụ cùng kit v3 có logo trắng nếu `background=dark`, logo đen nếu `background=light` và vị trí phụ đề riêng nếu `aspect=9:16`. Với bản dọc nền tối, chọn trắng, chỉ đổi vị trí khi người dùng bật tùy chọn. Nếu chưa biết nền thì vẫn cho áp kiểu chữ độc lập. Không áp logo ngẫu nhiên.

### Sẵn sàng cho thị trường quốc tế

- Tách ngôn ngữ giao diện, hội thoại, nội dung và nơi phân phối. Giữ nguyên tên riêng và văn bản mẫu. Tìm kiếm không dấu có thể gợi ý “Mây” khi gõ “may”, nhưng không tự coi hai tên là một. Thử bộ gõ tiếng Việt, Nhật, chữ Ả Rập xen số và Latin. Dùng người đọc thành thạo kiểm tra bản xuất cho từng hệ chữ.
- Kiểm thử bốn tỷ lệ app đang hỗ trợ. Lưu cỡ chữ tương đối theo cạnh ngắn, vị trí và lề theo khung gốc, có ghi đè riêng từng tỷ lệ. Xem cảnh báo theo loại đầu ra. [TikTok In-Feed Ads](https://ads.tiktok.com/resources/help/article/tiktok-auction-in-feed-ads?lang=vi) phân biệt vùng an toàn theo tỷ lệ, chú thích, định dạng bổ sung và LTR/RTL. Ghi nguồn và phiên bản của hướng dẫn nếu dùng. Không quy một lề cho mọi nền tảng.
- [Từng có báo cáo chữ bị cắt khi xuất bằng font riêng](https://community.adobe.com/bug-reports-728/captions-cutting-off-characters-when-using-custom-fonts-1331993). Ở P0 chỉ cam kết màu và cỡ với font dựng hiện có. Kiểm tra ký tự thiếu trước khi áp, nêu rõ giới hạn. Chỉ công bố hỗ trợ font mới hoặc RTL sau khi kiểm tra ghép chữ, xuống dòng, dấu câu, font dự phòng và MP4 giải mã. Đưa thử nghiệm font lên sớm nếu đây là điều kiện giao hàng của nhóm mục tiêu.

## 5. Kế hoạch kỹ thuật

Thay đổi tài liệu hiện tại thuộc L0. Khi triển khai, dữ liệu bền vững và ranh giới quyền thuộc L4, thay đổi timeline và kết quả dựng thuộc L3. Áp dụng mức cao nhất liên quan theo [verification](../verification.md).

### Tích hợp vào Emotion Studio

| Điểm hiện có | Việc cần làm |
| --- | --- |
| [Library](../../crates/library/src/lib.rs), [Creative DNA](../../crates/library/src/dna/mod.rs) và [điều kiện](../../crates/library/src/dna/resolve.rs) | Thêm module `brand` trong library. Tách phần so khớp điều kiện dùng chung khi có kiểm thử tương đương. Tái sử dụng nguyên tắc ID độc lập với tên, nháp, phiên bản, nguồn và bản ghim. File thật và vai trò tài sản thuộc kit. Giữ định dạng DNA hiện có. |
| [Trang Brand kits](../../crates/app/src/ui/brand.rs), [điều hướng](../../crates/app/src/page_actions.rs), [bộ chọn](../../crates/app/src/chat_picker/sections.rs) | Thay trang giới thiệu bằng danh sách và chi tiết. Bộ chọn kit dùng chung giữa Editor và Home. Giữ Rune trong app. Bổ sung khả năng theo ngữ cảnh ở [abilities](../../crates/app/src/abilities.rs). |
| [Chat DNA](../../crates/app/src/dna_chat.rs), [Writing](../../crates/agent/src/writing.rs), [request](../../crates/app/src/request.rs), [ghim DNA](../../crates/app/src/dna_editor.rs) | Tách trạng thái theo đích, kit, phiên bản và hội thoại. Tái sử dụng cơ chế duyệt văn bản và kiểm tra nháp, không trộn dữ liệu hai tính năng. Thêm phần tùy chọn vào request, đọc được tin cũ. |
| [Importer](../../crates/app/src/importer.rs), [media actions](../../crates/app/src/media_actions.rs), [History](../../crates/project/src/history.rs) | Chuẩn bị và kiểm tra bản sao tài sản trước, gom việc thêm tài sản, đặt logo và cập nhật chữ trong một nhóm `Edit`. Thử trên bản sao Project. Chỉ ghi khi toàn bộ nhóm đã duyệt còn hợp lệ. |
| [Phụ đề](../../crates/app/src/local_tools.rs), [Project](../../crates/project/src/lib.rs), [nguồn font](../../crates/render/src/sources.rs), [composition](../../crates/render/src/composition.rs) | Hiện phụ đề trở thành `Content::Text` giống chữ thường, renderer nạp Inter Medium. P0 dùng các clip được chọn hoặc track được xác nhận, không suy toàn bộ chữ là phụ đề. Dùng chung phép tính cỡ, màu, tọa độ cho Review và bản dựng. Không đưa logic đọc kit vào `render_frame`. |

### Luồng dữ liệu và bảo vệ dự án

1. **Lưu thư viện.** Dự kiến `<library>/.brand-kits/<kit-id>/` chứa bản tóm tắt, nháp, phiên bản bất biến, file nội bộ theo băm nội dung và hội thoại riêng. Kiểm tra file thực, giới hạn và đường dẫn trước khi sao chép. Không ghi đè khi trùng tên. Ghi xong file và phiên bản rồi mới đổi con trỏ hiện hành nguyên tử. Hết dung lượng giữ bản trước. Khôi phục tạo bản mới.
2. **Ghim và áp dụng tách nhau.** Ghim cục bộ theo dự án, ID kit, phiên bản và ngoại lệ. P0 ghi giá trị cụ thể và bản sao tài sản vào dự án theo định dạng hiện hành. Mở lại, phát và xuất được khi kit đã lưu trữ hoặc mất nguồn. Bản sao dự án giữ hình đã dựng, không kế thừa liên kết, quyền hay lịch sử kit. Đợi `Saver` trước khi đọc lại hoặc di chuyển. Giữ tài sản cho undo và redo.
3. **Xác định phạm vi.** Khi gửi, chụp kit, các ID và giá trị đã duyệt, DNA, nhãn bối cảnh, project, lựa chọn, khoảng và playhead. Dùng ID clip cùng dấu vết nội dung để phát hiện thay đổi. Khi mục bị thay thế, thiếu file, thay khóa hay quyền bị thu hồi, dừng và đưa về Review. Cập nhật kit không thay ngữ cảnh của tin đang chờ. Gỡ kit phải loại cả ngữ cảnh cũ khỏi lượt sau, kể cả phiên CLI, tóm tắt và lịch sử gửi lại.
4. **Xử lý yêu cầu.** Chat trong kit và chế độ đề xuất Brand trong Editor dùng đường văn bản riêng của Emotion, Claude hoặc Codex tương thích. **What will be sent** liệt kê đoạn văn, metadata đã chọn, đích gửi và mức tín dụng tối đa của Emotion hoặc khả năng tính vào hạn mức CLI. Không gửi file gốc, bí mật, dự án khác hay đường dẫn nội bộ. Không cấp công cụ Editor, không kế thừa trust từ project sang kit, luôn giữ kiểm tra quyền CLI. Antigravity vẫn ở Chat chỉnh sửa thông thường. Không có adapter tương thích thì dùng thao tác tay. Chat chỉnh sửa dự án hiện có giữ nguyên quyền riêng của nó. Thẻ kit không cấp thêm quyền.
5. **Duyệt có cấu trúc.** Agent chỉ trả văn bản hoặc danh sách thay đổi có loại thao tác, ID mục, bản nền, mã nháp, trường và giá trị. App tự đối chiếu ID, schema, phụ thuộc, phiên bản và phạm vi. Cấm lệnh hay đường dẫn tùy ý. Coi nội dung nhập là dữ liệu. Cho chọn từng nhóm độc lập, sửa lại hoặc bỏ. Từ chối đề xuất cũ, kết quả đến muộn sau Stop và áp dụng lặp cùng mã. Chạy lại trên video đã đạt yêu cầu trả về không cần sửa, không chồng thêm logo.
6. **Dựng và kiểm tra.** Với `Studio::locked` thì không áp dụng. Loại track khóa khỏi đề xuất, nêu lý do và chỉ áp phần còn lại khi đã duyệt. Nếu một phần bị khóa sau Review, hủy cả nhóm và tính lại. Giữ lời, timing, chuyển động, fade và mọi trường ngoài phạm vi. Đo màu và cỡ trực tiếp trên clip, đối chiếu logo theo nội dung đã chọn. Chỉ kết luận trên lớp và khoảng đã kiểm tra, không tuyên bố phát hiện logo in sẵn trong footage. Dùng proxy khi phát, bản gốc khi kiểm tra frame và xuất.
7. **Nâng cấp về sau.** Trước khi tự động cập nhật các lần sử dụng cũ, cần nhận biết phần đã áp và phần người dùng sửa riêng qua lưu, mở lại, undo, chia, nhân bản clip. Nếu chưa có liên kết tin cậy, yêu cầu chọn đích lại. Khi thêm liên kết hoặc font vào tài liệu, cập nhật [hợp đồng dự án](../../crates/library/project-template/AGENTS.md), fixture cũ và tăng `VERSION` nếu bản cũ sẽ hiểu sai. Không sao chép hay chia sẻ file font khi chưa có quyền sử dụng thích hợp.
8. **Quy mô.** Chỉ đọc tóm tắt khi mở danh sách, tải thumbnail và chi tiết theo nhu cầu, phân tích nền có hủy. Thử 1, 100 và 1.000 kit với file trùng tên. Đo thời gian tìm kiếm, bộ nhớ, dung lượng nhân bản và độ dài prompt. Lọc theo kit và ngữ cảnh, báo mục bị lược. Không bỏ âm thầm điều kiện bắt buộc. Chưa cần dịch vụ cloud cho bản thử.

## 6. Thứ tự giao hàng và điểm quyết định

Mỗi mốc có thể tách thành PR nhỏ. Mốc 0–4 tạo thành bản thử P0. Chỉ mở tính năng mà người dùng có thể hoàn tất.

| Mốc | Công việc chính | Điều kiện kết thúc |
| --- | --- | --- |
| 0 · Kiểm chứng | Quan sát luồng hiện tại, thử mẫu tương tác. Song song thử nghiệm font, phân biệt caption với chữ thường và khả năng tạo một bước undo cho cả logo lẫn kiểu chữ. | Chọn được công việc lặp lại đáng làm nhất. Nếu thiếu font riêng khiến nhóm mục tiêu không thể giao video thì chuyển phần font cần thiết vào P0 trước thử nghiệm thực tế. |
| 1 · Lưu từ video A | Tạo bằng tay, file cục bộ hoặc vùng chọn. Thêm nhóm, vai trò, điều kiện tùy ý, màu, kiểu chữ, logo PNG, lưu nháp, phiên bản và tìm nhiều kit. | Khởi động lại, tìm lại đúng kit giữa hai khách cùng tên file. Dùng được khi mất file nguồn và khi không có CLI. |
| 2 · Dùng trong video B | Chọn một lượt hoặc ghim. Xem và áp logo, màu, cỡ và vị trí độc lập. Hoàn tác, lưu lại và xuất thử. | Dùng chính kit vừa tạo trên video thứ hai. So khung trước/sau, giữ đúng timing và track khóa. Dùng lại không nhân đôi logo. Đây là mốc thử thao tác trực tiếp. |
| 3 · Chat AI | Làm song song với 2 sau khi có mô hình ở 1. Tạo kit qua nhiều lượt, quản lý nguồn và đề xuất. Nối sang Editor qua cùng cơ chế Review của 2. | Hai lượt tạo và sửa kit, duyệt một phần. Một yêu cầu nhiều bước trong Editor tạo đúng kết quả như thao tác tay. Không lẫn dữ liệu giữa hai khách. |
| 4 · Kiểm tra và thử với người dùng | Sau 2 và 3. Kiểm tra màu, cỡ, tài sản đã xác định, giữ ngoại lệ và sửa có chọn lọc. So sánh ba cách làm ở mục 7. | Có video xuất, thời gian, sai lệch và phản hồi theo nhóm. Chỉ mở rộng khi vượt điều kiện an toàn và giá trị. |
| 5 · Biến thể và cập nhật | P1 theo nhu cầu quan sát được. Ưu tiên font và hệ chữ, thuật ngữ, biến thể so với gốc, xem nơi đang dùng và nâng phiên bản từng dự án. Thử hành động đã lưu nếu người dùng phải lặp câu lệnh. Sau đó mới thêm đồng thương hiệu, Home hoặc nhạc hiệu nếu có nhu cầu. | Một thay đổi ở bản gốc áp được cho biến thể đã chọn, giữ chỉnh sửa địa phương và các dự án đã bàn giao. Kiểm tra từng hệ chữ trên MP4. |
| 6 · Mở rộng có điều kiện | P2. Thử đọc website, PDF, video phẳng khi nhập tay thực sự tốn thời gian. Thử gói chia sẻ khi thường xuyên bàn giao. Cân nhắc quyền nhóm và cloud khi có quy trình cần nhiều người. | Có bằng chứng nhu cầu riêng cho từng nhánh. Nguồn trích xuất truy được, người dùng duyệt, quản lý được dữ liệu gửi và chi phí. |

**Để sau bản thử** — Đọc website như trang minh họa hiện tại, tự thiết kế logo mới, sinh giọng trả phí, đồng loạt ghi lại nhiều dự án và tự học mọi lần chỉnh. Chưa có bằng chứng đủ mạnh rằng các hạng mục này giúp giao video thứ hai tốt hơn. Với tác vụ trả phí về sau, dùng [AI runtime](../ai-providers.md), xem dữ liệu và chi phí, kiểm tra hạn mức, không tự thử lại khi chưa rõ nhà cung cấp đã nhận yêu cầu hay chưa.

## 7. Đo giá trị với người dùng thật

**Khám phá trước khi xây rộng.** Đề xuất mời 12 người, gồm 4 creator định kỳ, 4 editor làm nhiều khách và 4 người làm phiên bản đa thị trường. Chọn người vừa làm ít nhất hai video chung nhận diện trong tháng qua. Bảo đảm có người làm ngoài tiếng Anh, bao gồm hệ chữ CJK và RTL. Đây là mẫu định tính có chủ đích. Chưa thể dùng để suy ra quy mô hay mức sẵn sàng chi trả.

- Xin xem cách họ làm hai video gần nhất hoặc dùng bản đã ẩn thông tin. Hỏi “Lần trước khách đổi logo, bạn đã phải sửa những đâu?”, “Phần nào bạn cố ý giữ khác?”, “Bản nào đã bị trả lại và vì sao?”. Ghi công việc lặp lại, thời gian tìm tài sản, cách dùng bản sao/template và chi phí sửa. Hỏi cả khi cách hiện tại đã đủ nhanh.
- Đưa hai tình huống sau khi quan sát. Một tình huống chỉ đổi màu. Tình huống kia dùng nhiều dòng phụ đề, một logo, một lớp khóa và một ngoại lệ. Nếu người thử không biết trước khi bấm phần nào sẽ thay đổi, sửa Review trước.
- So sánh **A** cách quen dùng, kể cả nhân bản dự án hoặc template, **B** kit thao tác tay, **C** kit có chat. Đảo thứ tự và dùng ba bộ đầu vào tương đương để giảm hiệu ứng học. Ghi riêng thời gian tạo kit và chờ agent. Có người chấm đầu ra theo cùng brief mà không biết phương án. Báo số ca thất bại cùng thời gian của ca thành công. Không biến ca bỏ dở thành thời gian bằng 0.

| Chỉ số | Cách tính | Ngưỡng thử đề xuất |
| --- | --- | --- |
| Thời gian làm video thứ hai đạt brief | Từ khi mở video B có nội dung sẵn đến lúc đạt checklist nhận diện, gồm tìm, chờ, duyệt và sửa. Tính mức giảm từng cặp `(A − B) / A`, lấy trung vị, báo theo nhóm. Theo dõi thêm tổng thời gian cho hai video, gồm tạo kit. | B nhanh hơn A ít nhất 30% ở trung vị và không tăng lỗi. Ví dụ từ 10 xuống 7 phút là 30%. |
| Lợi ích riêng của chat | Cùng phép tính `(B − C) / B` trên bài nhiều bước. Đếm trường hợp phải làm lại vì agent đổi sai và số vòng hội thoại. | C nhanh hơn B ít nhất 20% ở trung vị trên bài nhiều bước, chất lượng không giảm. Nếu không đạt, ưu tiên điều khiển trực tiếp và tìm bước mà chat giúp thật. |
| Chất lượng và an toàn | Số bài đạt ngay lần đầu trên tổng bài đã bắt đầu. Ghi riêng số vụ nhầm khách, lộ dữ liệu, sửa track khóa, đổi lời hoặc timing ngoài yêu cầu, sai bản và hỏng undo. | Không chấp nhận sự cố nghiêm trọng. Dừng mở rộng khi có sự cố, khắc phục và kiểm thử hồi quy. |
| Dùng lại trong 14 ngày | Số người áp cùng kit thành công lên dự án thứ hai khác ID, không hoàn tác ngay, chia cho số người đã áp lần đầu và có đủ 14 ngày theo dõi. Tính thêm tỷ lệ trong nhóm thực sự có video thứ hai. Không tính xem trước, chỉ ghim hoặc chỉ nhân bản. | Đánh giá sau pilot theo nhịp xuất bản. Ví dụ 6/12 người dùng lại, trong khi 8 người có cơ hội, báo cả 50% và 75%. Đây là ví dụ tính, chưa có dữ liệu. |

Chỉ thu với sự đồng ý. Dùng mã ẩn danh, thời lượng, loại thao tác, kết quả và lý do bỏ qua. Không thu tên khách, prompt, đường dẫn hoặc media. Mẫu nhỏ dùng để phát hiện vấn đề. Trước khi phát hành rộng cần kiểm chứng lại trên nhóm lớn hơn, có đủ kỳ quan sát và phân tích riêng các thị trường chưa đại diện.

## 8. Nghiệm thu và phục hồi

Bảng này là kế hoạch kiểm thử cho tính năng, chưa phải kết quả chạy. Đối chiếu [product rules](../product/rules.md).

| Ban đầu | Thao tác | Kết quả quan sát được | Bằng chứng cần có |
| --- | --- | --- | --- |
| Thư viện trống, không có CLI | Lưu bộ một màu, thêm vai trò tùy ý, mở lại, mất nguồn | Dùng đúng bản nội bộ. Không cần website hay tài khoản. | Unit và round-trip trên thư viện tạm |
| Tên file trùng, thư viện có bản mới | Mở dự án ghim v1, dùng v2 một lần rồi mở lại | Ghim vẫn v1. Không lẫn khách. Giá trị đã áp giữ nguyên. | PRJ-01, MEDIA-01, DNA-01, so băm và frame |
| Hai tin chờ với kit khác nhau | Đổi vùng chọn, agent, gỡ thẻ, thu hồi trust, dừng lượt | Đúng bản và thời điểm đã chụp, không dùng lại quyền hay ngữ cảnh hết hạn. Kết quả muộn bị bỏ. | CHAT-01/02, agent mô phỏng, Allow once, kiểm tra payload |
| Nháp đã thay hoặc nguồn chứa chỉ dẫn lạ | Duyệt một phần, phát lại đề xuất hoặc nhập ID ngoài kit | Không ghi nhầm, không thực thi nội dung nguồn, không lặp thay đổi. | Kiểm thử hợp đồng và nguyên tắc DNA-02 |
| Không đủ dữ kiện, DNA và kit mâu thuẫn | Thử dọc, ngang, đổi nền, đổi thị trường | Hiển thị lý do và phần cần chọn. Không âm thầm thay logo hoặc font. | Bảng tình huống cho bộ giải điều kiện và Review |
| Track khóa, clip chạm một phần khoảng, hoặc Studio bị khóa | Xem, đổi khóa sau Review, áp, hoàn tác và làm lại | Bỏ qua có lý do, không sửa một phần clip ngoài phạm vi. Áp lại trên đích hợp lệ chỉ có một bước undo. | TL-01/03, DNA-03, so tài liệu và tài sản |
| Lỗi ghi, file hỏng, thoát giữa chừng | Khởi động lại, nạp dự án cũ, chuyển thư viện | Không đánh mất bản cũ hay ghi nửa nhóm. Không chạy lại tác vụ. | PRJ-01, MEDIA-01, fixture cũ, thử lỗi ghi |
| Bốn tỷ lệ và nhiều hệ chữ | So frame trước/sau, MP4 giải mã, hủy xuất | Đúng logo, màu, cỡ, lời và thời gian trong phạm vi hỗ trợ. Báo thiếu glyph. Tệp đích cũ còn khi hủy. | VIDEO-01, EXP-01, golden frames và kiểm tra trực quan |
| Cửa sổ 860 × 560, tên dài, bộ gõ đang ghép | Tìm kiếm, đổi tab, cuộn đến cuối, duyệt bằng phím | Không mất focus, không gửi sớm, tới được mọi lựa chọn. | UI-01, Rune và ảnh chụp |
| Provider mất kết nối hoặc thiếu khóa | Mô phỏng kể cả hết hạn chờ sau gửi | Luồng P0 không gọi provider tạo media. Luồng trả phí sau này không tự gửi lại, không lộ khóa. | AI-01/02/03, provider mô phỏng |

Khi triển khai, viết test phân biệt hành vi trước, chạy `cargo xtask verify --plan` rồi `cargo xtask verify`. Bổ sung `--ai`, `--ui`, `--render` theo phần còn thiếu, dùng dự án tạm với `EMOTION_STUDIO_LIBRARY` và `RUNE_PREFS_DIR` riêng. Rà soát độc lập thay đổi L3/L4. Ghi riêng bằng chứng mô phỏng, CLI thật, khung hình xuất và thử nghiệm với người dùng.
