#ifndef MS_RTC_RTP_CODECS_H265_HPP
#define MS_RTC_RTP_CODECS_H265_HPP

// Veyvox: mediasoup had H265 until 3.16 and took it out. This is the part that calls need:
// every packet goes out, as with H264 that has no Dependency Descriptor, and a key frame is
// known as one, so that somebody can be given another stream there. See RFC 7798.

#include "common.hpp"
#include "Utils.hpp"
#include "RTC/RTP/Codecs/H264.hpp"
#include "RTC/RTP/Packet.hpp"

namespace RTC
{
	namespace RTP
	{
		namespace Codecs
		{
			class H265
			{
			private:
				// NAL unit types. A key frame begins with the parameter sets.
				static constexpr uint8_t Vps{ 32 };
				static constexpr uint8_t Sps{ 33 };
				static constexpr uint8_t AggregationPacket{ 48 };
				static constexpr uint8_t FragmentationUnit{ 49 };
				static constexpr size_t HeaderLength{ 2 };

				static uint8_t GetType(uint8_t firstByte)
				{
					return (firstByte >> 1) & 0x3F;
				}

				static bool IsParameterSet(uint8_t type)
				{
					return type == Vps || type == Sps;
				}

			public:
				// The state of a stream is that of H264, as is what is done with a packet.
				using EncodingContext = H264::EncodingContext;

				static bool IsKeyFrame(const uint8_t* data, size_t len)
				{
					if (len <= HeaderLength)
					{
						return false;
					}

					const uint8_t type = GetType(data[0]);

					if (type == AggregationPacket)
					{
						size_t offset{ HeaderLength };

						// Each unit has two bytes with its length before it.
						while (offset + 2 < len)
						{
							const size_t unitLength = Utils::Byte::Get2Bytes(data, offset);

							if (IsParameterSet(GetType(data[offset + 2])))
							{
								return true;
							}

							offset += 2 + unitLength;
						}

						return false;
					}

					if (type == FragmentationUnit)
					{
						const uint8_t header = data[HeaderLength];

						return (header & 0x80) != 0 && IsParameterSet(header & 0x3F);
					}

					return IsParameterSet(type);
				}

				[[nodiscard]] static bool ProcessRtpPacket(RTP::Packet* packet)
				{
					auto payloadDescriptor = std::make_unique<H264::PayloadDescriptor>();

					payloadDescriptor->isKeyFrame =
					  H265::IsKeyFrame(packet->GetPayload(), packet->GetPayloadLength());

					packet->SetPayloadDescriptorHandler(
					  std::make_unique<H264::PayloadDescriptorHandler>(std::move(payloadDescriptor)));

					return true;
				}
			};
		} // namespace Codecs
	} // namespace RTP
} // namespace RTC

#endif
