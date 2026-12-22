# Module AI cho Emotion Studio

## Phạm vi triển khai hiện tại

Hai crate `emotion-ai-core` và `emotion-ai-runtime` cung cấp hợp đồng, định tuyến, ngân sách số lượt gửi và nhật ký. Các [adapter](../crates/app/src/ai/providers/mod.rs) được biên dịch cùng ứng dụng. CLI dùng Unix socket của phiên agent đang chạy. Màn hình **Settings → AI Providers** gồm Connections, Generate và Plans. Mọi kế hoạch được duyệt tại app.

| Tác vụ | ElevenLabs | Gemini |
|---|---|---|
| `speech.generate.v1` | Có, tùy chọn timing | Có |
| `dialogue.generate.v1` | Có, tùy chọn timing | Hai giọng |
| `sound.generate.v1`, `music.generate.v1` | Có | Chưa tích hợp |
| `audio.transcribe.v1`, `audio.align.v1` | Có | Chưa tích hợp |
| `audio.analyze.v1`, `image.generate.v1` | Chưa tích hợp | Có |

Lệnh đang hỗ trợ trong phiên chat gồm `studio ai providers`, `list`, `models`, `voices CONNECTION`, `describe TASK`, `propose JSON`, `propose --stdin`, `usage`, `status PLAN` và `results PLAN`. Không có lệnh phê duyệt. Mẫu của giao thức hiện tại dùng chỉ số bước bắt đầu từ 0.

```json
[
  {"capability":"speech.generate.v1","input":{"text":"Chào chị!","voice":"@Lan","timing":true},"at_ms":1000},
  {"capability":"sound.generate.v1","input":{"text":"door chime","duration_ms":1200},"after":0,"at_ms":200},
  {"capability":"image.generate.v1","target":{"provider":"gemini"},"input":{"text":"A sunlit stationery shop"}}
]
```

Dùng `target.connection` và `target.model` để chỉ định đích cụ thể. Với `fresh: true`, app chỉ tạo bản mới sau khi duyệt. Hỗ trợ tối đa 32 bước, 3 tài khoản song song, 1 tác vụ mỗi tài khoản, tệp audio tải lên tối đa 12 MB và phản hồi tối đa 64 MB. Bước `after` chờ bước trước thành công và dùng độ dài đầu ra làm mốc đặt clip, không tự chuyển tệp sang provider khác. App lưu riêng số liệu từng đơn vị do API trả về. Trần gửi là tổng lượt đã gửi hoặc giữ chỗ, không phải trần tiền hoặc token. Lượt chưa rõ trạng thái vẫn tính vào trần.

Phần dưới ghi lại thiết kế định hướng. Các ví dụ mở rộng như `require`, `extensions`, giao diện MCP, hạn mức tiền, tự động chọn theo giá hoặc chất lượng, hủy từ xa và polling của API chạy nền chưa nằm trong giao thức hiện tại.

## Trải nghiệm mong muốn

> Dùng Gemini tạo ảnh mở đầu. Đọc phần giới thiệu bằng giọng Lan đã chọn cho series. Tạo tiếng chuông cửa lúc khách bước vào. Giữ nguyên nhạc nền.

1. Agent đọc danh sách tác vụ khả dụng và kiểm tra tài nguyên đang có. Studio tra giọng Lan đã lưu. Giả sử giọng đó thuộc ElevenLabs, Studio giữ nguyên nhà cung cấp và ID giọng.
2. **Review generation plan** hiển thị riêng ba yêu cầu tạo ảnh, giọng và tiếng chuông. Mỗi dòng ghi nhà cung cấp, tài khoản, model, nội dung hoặc tệp gửi đi, số lượt, chi phí ước tính nếu có và vị trí dự kiến trên Timeline. Nhạc nền không được gửi đi.
3. Sau khi duyệt, app chạy các bước độc lập trong giới hạn của từng tài khoản. Tệp hoàn tất có thể nghe hoặc xem ngay. Nếu ảnh lỗi, giữ lại giọng và tiếng chuông đã tạo.
4. Studio đo thời lượng thật và đưa ra bản xem trước thay đổi. **Add to Media** giữ tài nguyên. **Apply to Timeline** áp dụng các chỉnh sửa thành một bước Undo. Undo không hoàn lại chi phí đã phát sinh.

Trong **Settings → AI Providers**, người dùng kết nối từng tài khoản, bật tác vụ được phép, chọn model mặc định và giới hạn sử dụng. Trong Chat, chọn **# → Generate speech** rồi để **Auto** hoặc chỉ định provider, model và voice. Cho phép ghim giọng theo nhân vật. Agent chat và provider tạo nội dung là hai lựa chọn độc lập.

## Phân chia module Rust

Ưu tiên các crate biên dịch cùng ứng dụng. Một bản phát hành xác định rõ các adapter có thể chạy. Chưa cần nạp mã plugin từ thư mục dự án.

| Module dự kiến | Trách nhiệm | Giới hạn |
|---|---|---|
| `crates/ai-core` | Kiểu dữ liệu tác vụ, phiên bản, ràng buộc, lỗi, kết quả và giao diện adapter | Không phụ thuộc Rune, HTTP hay định dạng dự án |
| `crates/providers/elevenlabs`, `crates/providers/gemini` | Kết nối, danh mục, xác thực tham số, chuyển đổi yêu cầu và phản hồi, báo mức sử dụng | Không sửa Timeline, không cấp quyền, không tự chuyển nhà cung cấp |
| `crates/ai-runtime` | Đăng ký adapter, chọn model, lập kế hoạch, kiểm tra phê duyệt, giữ ngân sách, hàng đợi và phục hồi | Không chứa nhánh theo tên provider |
| `crates/app` | Khởi tạo registry, cung cấp kho khóa, UI Rune, giao tiếp CLI, nhập Media và áp dụng chỉnh sửa | Chỉ phần khởi tạo cần biết danh sách adapter |

Adapter và runtime cùng phụ thuộc `ai-core`. App ghép các thành phần khi khởi động. Có thể bắt đầu bằng module Rust nội bộ với cùng ranh giới trước khi tách crate. Không cần dịch vụ mạng riêng cho bản desktop.

## Hợp đồng theo tác vụ

Tên tác vụ có phiên bản và mô tả rõ dữ liệu vào, dữ liệu ra, đơn vị đo, điều kiện bắt buộc và tham số tùy chọn. Mỗi adapter chỉ đăng ký các tác vụ nó triển khai. Một provider có thể đăng ký nhiều tác vụ. Một tác vụ có thể có nhiều provider.

| Tác vụ | Đầu vào chính | Đầu ra tối thiểu | Khả năng bổ sung |
|---|---|---|---|
| `speech.generate.v1` | Lời đọc, ngôn ngữ, lựa chọn giọng | Âm thanh | Mốc thời gian, chỉ dẫn biểu cảm |
| `dialogue.generate.v1` | Danh sách lượt thoại và người nói | Âm thanh | Phân đoạn theo người nói, mốc từng ký tự |
| `sound.generate.v1` | Mô tả âm thanh | Âm thanh | Thời lượng đích, lặp liền mạch |
| `audio.analyze.v1` | ID bản thu, câu hỏi | Văn bản hoặc dữ liệu có cấu trúc | Phân biệt người nói |
| `image.generate.v1` | Mô tả, tỉ lệ khung | Ảnh | Ảnh tham chiếu, nền trong suốt |

Mỗi đăng ký gắn với một bộ `provider_id / connection_id / model_id / capability_id`. Phần chung dùng kiểu Rust. Tham số riêng nằm trong `extensions.<provider_id>` và được kiểm tra theo schema do adapter công bố. Từ chối tham số lạ. Không bỏ qua yêu cầu bắt buộc để chạy bằng model khác. Với chức năng riêng chưa có hợp đồng chung, cho phép tên có phạm vi như `elevenlabs.voice_design.v1`.

Ví dụ yêu cầu do agent đề xuất trước khi chọn model và duyệt

```json
{
  "id": "scene-2-intro",
  "capability": "speech.generate.v1",
  "input": {
    "text": "Chào chị, em có thể giúp gì cho chị ạ?",
    "language": "vi",
    "voice_ref": "character:lan"
  },
  "require": { "timing": "character" },
  "prefer": { "provider": "elevenlabs" }
}
```

Studio kiểm tra danh mục model, quyền tài khoản, chính sách dự án, lựa chọn người dùng và ràng buộc đầu ra. Chỉ xếp hạng các ứng viên thỏa tất cả điều kiện. Chọn đích cụ thể trước khi duyệt. Nếu thiếu timing, đề xuất thêm bước căn lời có chi phí và nội dung gửi đi riêng. Nếu thiếu giọng đã ghim, hỏi người dùng chọn lại.

Ví dụ thực tế, [Gemini TTS](https://ai.google.dev/gemini-api/docs/speech-generation) có chế độ một người và hội thoại hai người. [ElevenLabs Dialogue](https://elevenlabs.io/docs/api-reference/text-to-dialogue/convert-with-timestamps) có API trả phân đoạn giọng và timing. Số người nói tối đa và độ chi tiết timing thuộc từng model và phương thức gọi. [Danh sách model Gemini](https://ai.google.dev/api/models) cung cấp phương thức hỗ trợ, nhưng adapter vẫn phải xác nhận hợp đồng đầu ra trước khi mở cho agent. Có thể thêm [phân tích âm thanh](https://ai.google.dev/gemini-api/docs/audio) và [tạo ảnh](https://ai.google.dev/gemini-api/docs/image-generation) mà giữ nguyên cơ chế duyệt.

## Giao diện adapter và agent

| Thao tác của adapter | Kết quả |
|---|---|
| `discover(connection)` | Danh mục theo tài khoản, phiên bản, thời hạn cache và trạng thái khả dụng |
| `validate(request, model)` | Tham số đã chuẩn hóa hoặc lý do không đáp ứng |
| `estimate(request)` | Số lượng, đơn vị và mức chắc chắn, có thể là chưa biết |
| `submit(approved_request, context)` | Kết quả ngay, mã tác vụ từ xa hoặc trạng thái chưa xác định |
| `poll(handle)`, `cancel(handle)` | Cập nhật trạng thái cho provider có hỗ trợ tác vụ nền |

App cung cấp HTTP client đã giới hạn đích, thông tin xác thực theo tài khoản và luồng đọc ghi tệp cho adapter tích hợp. Adapter xuất tệp tạm qua runtime kèm loại nội dung, timing tùy chọn, mã yêu cầu và số liệu sử dụng nếu có. Studio kiểm tra định dạng, kích thước, thời lượng trước khi trả ID tài nguyên cho agent.

Mở rộng [studio CLI](../crates/app/src/tools.rs) dùng chung cho các agent. CLI chuyển yêu cầu tới app qua IPC cục bộ, ràng buộc với phiên agent và dự án đang mở. Có thể bổ sung MCP dùng cùng giao diện sau này.

```sh
studio ai list --capability speech.generate.v1
studio ai describe dialogue.generate.v1
studio ai propose --stdin
studio ai status PLAN_ID
studio ai results PLAN_ID
```

Agent nhận schema cần dùng, lý do bị chặn, ID, thời lượng và trạng thái. App giữ quyền duyệt. Không cung cấp lệnh phê duyệt, HTTP tùy ý, đọc khóa hay đường dẫn kho khóa. Giới hạn dữ liệu đầu vào ở ID tài nguyên đã được app kiểm tra thuộc dự án. Không trao quyền thực thi chỉ vì có tệp kế hoạch trong dự án.

## Quyền, chi phí và khả năng phục hồi

- **Mặc định** giữ duyệt từng lần gửi như ElevenLabs hiện nay. Có thể mở thêm duyệt theo lô hữu hạn. Quyền **Trust this project** chỉ áp dụng cho tin Chat. Thay provider, tài khoản, model, nội dung, tệp, giới hạn hoặc số lượt sau khi duyệt làm mất hiệu lực duyệt của bước đó. Với đầu vào phụ thuộc kết quả chưa biết, hiển thị lại nội dung thực tế trước khi gửi ra ngoài.
- **Kho khóa** tách theo provider và ID kết nối do app cấp. Giữ nguyên định dạng, đường dẫn và cách đọc bản ElevenLabs hiện tại cho kết nối mặc định. Các kết nối mới dùng tệp riêng và gắn danh tính kết nối vào dữ liệu xác thực khi mã hóa. Chỉ chuyển từ Keychain khi người dùng chọn. Không đưa khóa vào CLI, prompt, log hoặc project. Tiến trình có quyền đọc cả hai tệp của kho tự mở khóa vẫn có thể lấy khóa. Muốn cách ly agent chạy cùng tài khoản cần thêm giới hạn truy cập hệ điều hành.
- **Chi phí** theo dõi theo tài khoản và đơn vị gốc. Không cộng credit với token hoặc tiền. Giữ chỗ ngân sách trước khi chạy song song, đối soát số thực tế khi có phản hồi. Nếu không có chặn trên đáng tin cậy, yêu cầu duyệt riêng hoặc chặn khi đặt trần cứng. [ElevenLabs](https://elevenlabs.io/docs/api-reference/authentication) còn cho giới hạn quyền và hạn mức trên key.
- **Hàng đợi** lưu trạng thái từng bước và quan hệ phụ thuộc ngoài project. Giới hạn đồng thời theo tài khoản và toàn app. Một provider bị giới hạn tốc độ không làm nghẽn provider khác. Truyền tệp theo luồng, giới hạn dung lượng tạm. Không đưa dữ liệu nhị phân lớn vào context của agent.
- **Khôi phục** ghi nhận ý định gửi trước khi gọi. Nếu app thoát hoặc timeout sau khi có thể đã gửi, đối soát bằng mã tác vụ nếu có. Nếu chưa xác định, đánh dấu `unknown`, giữ phần ngân sách liên quan và không tự gửi lại. Dừng chờ không đồng nghĩa nhà cung cấp đã hủy tính phí.
- **Tái sử dụng** lưu nguồn gốc đầu ra theo dự án, tài khoản, model, phiên bản, tham số, giọng và nội dung đầu vào. Cho phép chọn dùng lại hoặc tạo phiên bản mới. Tạo từng câu riêng nếu cần sửa từng câu. Đánh giá lại timing của các bước phụ thuộc khi thay bản thu.

## Lộ trình và điều kiện nghiệm thu

1. Bọc [TTS ElevenLabs hiện tại](../crates/app/src/services.rs) bằng adapter đầu tiên và thêm provider giả để kiểm tra hợp đồng. Giữ `#elevenlabs`, `Op::Eleven`, workflow đã lưu, giọng, model, [kho khóa](../crates/app/src/services/vault.rs) và duyệt từng lượt. Chứng minh không phát sinh yêu cầu trả phí khi chỉ mở Settings hoặc chạy test.
2. Thêm Gemini TTS và danh mục theo tài khoản. Kiểm thử hai tài khoản, giọng trùng tên, model thiếu tính năng và key thiếu quyền. Thêm một adapter giả thứ ba cho tác vụ đã có chỉ cần đăng ký tại nơi khởi tạo, không sửa Chat, Review hoặc scheduler.
3. Nối CLI vào cùng runtime, hiển thị kế hoạch trong Chat. Kiểm thử đổi đầu vào sau duyệt, truy cập chéo dự án, timeout, khởi động lại, hủy, tránh gửi trùng và giữ kết quả từng phần. Kiểm tra cả cửa sổ hẹp.
4. Mở rộng sang ảnh, phân tích, hiệu ứng và công việc chạy lâu. Với loại đầu ra mới, bổ sung hợp đồng và bộ xem trước phù hợp. Đo giới hạn tải theo provider bằng adapter giả trước khi thử API thật có tính phí.
5. Tái sử dụng kết quả tương thích trong cùng dự án, đồng bộ thời lượng và phụ đề, nhập Media và áp dụng các bước đã hoàn tất vào Timeline trong một lần Undo.
