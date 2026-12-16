#pragma once
#include <array>
#include <cstdint>
#include <cstring>

namespace lite_monitor {
using Byte = uint8_t;
using Block = std::array<Byte, 256>;
inline void put16(Byte* b, unsigned value) {
    b[0]=Byte(value);
    b[1]=Byte(value>>8);
}
inline void finish(Byte* b, unsigned len) {
    Byte sum=0;
    for(unsigned i=0;i+1<len;i++) sum+=b[i];
    b[len-1]=Byte(0-sum);
}
inline void text(Byte* d, Byte tag, const char* s) {
    d[3]=tag;
    memset(d+5,' ',13);
    const auto len=strlen(s);
    memcpy(d+5,s,len);
    if(len<13) d[5+len]=10;
}

// The slot, not the requesting process, determines the PnP model and serial.
// 1080p is the panel's native timing. The mode callback selects the requested
// desktop mode independently, including modes larger than a 12-bit EDID DTD.
inline Block make(unsigned slot, bool extended) {
    Block bytes{};
    auto* e=bytes.data();
    constexpr Byte intro[]={
        0,255,255,255,255,255,255,0, 0x32,0x84, // LTD
        1,0x71,1,0,0,0,0,36, 1,4,0xa2,53,30,120,0x06,
        0xee,0x91,0xa3,0x54,0x4c,0x99,0x26,0x0f,0x50,0x54
    };
    memcpy(e,intro,sizeof intro);
    e[10]=e[12]=Byte(1+slot);
    memset(e+38,1,16);
    // 148.5 MHz, 2200 x 1125 total, 1920 x 1080 active, 530 x 300 mm.
    constexpr Byte dtd[]={0x02,0x3a,0x80,0x18,0x71,0x38,0x2d,0x40,
        0x58,0x2c,0x45,0,0x12,0x2c,0x21,0,0,0x1e};
    memcpy(e+54,dtd,sizeof dtd);
    char name[]="LiteDisplay 1";
    name[12]=char('1'+slot);
    text(e+72,0xfc,name);
    char serial[]="LD-0001";
    serial[6]=char('1'+slot);
    text(e+90,0xff,serial);
    e[111]=0x10; // dummy descriptor
    e[126]=extended?1:0;
    finish(e,128);
    if(!extended)return bytes;

    // DisplayID 2.0 inside an EDID extension. Both checksum domains matter.
    auto* x=e+128;
    x[0]=0x70; x[1]=0x20; x[3]=4; // desktop productivity
    auto* product=x+5;
    product[0]=0x20;
    product[2]=12+13;
    product[3]=0x02; product[4]='L'; product[5]='D'; // locally administered vendor ID
    memcpy(product+6,e+10,6);
    product[13]=26; product[14]=13;
    memcpy(product+15,name,13);

    auto* parameters=product+28;
    parameters[0]=0x21; parameters[2]=29;
    put16(parameters+3,5300); put16(parameters+5,3000);
    put16(parameters+7,1920); put16(parameters+9,1080);
    // sRGB primaries and D65 white point as pairs of 12-bit coordinates.
    constexpr unsigned colors[][2]={{2621,1352},{1229,2458},{614,246},{1281,1348}};
    for(unsigned i=0;i<4;i++){
        auto* p=parameters+12+i*3;
        auto a=colors[i][0], b=colors[i][1];
        p[0]=Byte(a); p[1]=Byte((a>>8)|(b<<4)); p[2]=Byte(b>>4);
    }
    for(unsigned offset:{24u,26u,28u}) put16(parameters+offset,0x8000);
    parameters[30]=2; parameters[31]=120;
    auto* timing=parameters+32;
    timing[0]=0x22; timing[2]=20; // Type VII, revision 0
    const unsigned clock=148500-1;
    auto* t=timing+3;
    put16(t,clock); t[2]=Byte(clock>>16); t[3]=0x84;
    put16(t+4,1919); put16(t+6,279); put16(t+8,0x8000|87); put16(t+10,43);
    put16(t+12,1079); put16(t+14,44); put16(t+16,0x8000|3); put16(t+18,4);
    x[2]=Byte(t+20-(x+5));
    finish(x+1,5+x[2]);
    finish(x,128);
    return bytes;
}
} // namespace lite_monitor
