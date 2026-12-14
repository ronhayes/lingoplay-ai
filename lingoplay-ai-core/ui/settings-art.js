// Static artwork from the supplied Elite Max Pro template.
const elitePaths = {
  "monitor": "M3 4h18v13H3z M8 21h8m-4-4v4",
  "chip": "M7 7h10v10H7z M9 2v5m6-5v5M9 17v5m6-5v5M2 9h5m-5 6h5m10-6h5m-5 6h5",
  "caption": "M3 5h18v14H3z M6 13h5m3 0h4M6 16h3m3 0h6",
  "image": "M3 4h18v16H3z M3 16l6-6 4 4 3-3 5 5M16 8h.01",
  "sliders": "M4 6h16M4 12h16M4 18h16 M9 3v6m6 0v6m-7 0v6",
  "game": "M6 8h12c2 0 3 3 4 7 1 4-2 5-4 3l-3-3H9l-3 3c-2 2-5 1-4-3 1-4 2-7 4-7ZM7 10v5m-2.5-2.5h5m7-1h.01m3 2h.01",
  "reset": "M3 10a9 9 0 1 1 2 8M3 4v6h6",
  "check": "M5 12l4 4L19 6",
  "bolt": "M13 2 4 14h7l-1 8 10-12h-7z",
  "arrow": "M15 5l-7 7 7 7",
  "obs": "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18ZM12 3c-3 5-2 8 3 10m5 3c-6 0-8-2-9-7M4 16c3-5 6-6 10-3",
  "support": "M3 13v-2a9 9 0 0 1 18 0v2M3 12h4v7H3zM17 12h4v7h-4zM17 19v2h-5",
  "update": "M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5"
};
const eliteResolution = `<div aria-label="وضوح تصویر" class="seg" dir="ltr" id="resolutionSeg" role="group">
  <button aria-pressed="false" data-val="SD" type="button"><span class="res-icon"><svg aria-hidden="true" fill="none" viewbox="0 0 48 30"><rect height="20" rx="1.5" stroke="currentColor" stroke-width="1.4" width="30" x="9" y="5.0"></rect><path d="M21 27h6m-3-2v2" stroke="currentColor"></path><path d="M13 18v-8h8" opacity=".55" stroke="currentColor"></path></svg></span><b>SD</b><small>720 × 480</small></button>
  <button aria-pressed="false" data-val="HD" type="button"><span class="res-icon"><svg aria-hidden="true" fill="none" viewbox="0 0 48 30"><rect height="21" rx="1.5" stroke="currentColor" stroke-width="1.4" width="32" x="8" y="4.5"></rect><path d="M21 27h6m-3-2v2" stroke="currentColor"></path><path d="M12 18v-8h8" opacity=".55" stroke="currentColor"></path></svg></span><b>HD</b><small>1280 × 720</small></button>
  <button aria-pressed="false" data-val="FHD" type="button"><span class="res-icon"><svg aria-hidden="true" fill="none" viewbox="0 0 48 30"><rect height="22" rx="1.5" stroke="currentColor" stroke-width="1.4" width="34" x="7" y="4.0"></rect><path d="M21 27h6m-3-2v2" stroke="currentColor"></path><path d="M11 18v-8h8" opacity=".55" stroke="currentColor"></path></svg></span><b>FHD</b><small>1920 × 1080</small></button>
  <button aria-pressed="false" data-val="2K" type="button"><span class="res-icon"><svg aria-hidden="true" fill="none" viewbox="0 0 48 30"><rect height="23" rx="1.5" stroke="currentColor" stroke-width="1.4" width="36" x="6" y="3.5"></rect><path d="M21 27h6m-3-2v2" stroke="currentColor"></path><path d="M10 18v-8h8" opacity=".55" stroke="currentColor"></path></svg></span><b>2K</b><small>2560 × 1440</small></button>
  <button aria-pressed="false" data-val="4K" type="button"><span class="res-icon"><svg aria-hidden="true" fill="none" viewbox="0 0 48 30"><rect height="24" rx="1.5" stroke="currentColor" stroke-width="1.4" width="38" x="5" y="3.0"></rect><path d="M21 27h6m-3-2v2" stroke="currentColor"></path><path d="M9 18v-8h8" opacity=".55" stroke="currentColor"></path></svg></span><b>4K</b><small>3840 × 2160</small></button></div>`;
const eliteRates = `<div aria-label="نرخ پیش‌نمایش" class="rate plus-rate" dir="ltr" id="fpsRate" role="group">
  <button aria-pressed="false" data-val="30" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="" style="--i:2"></i><i class="" style="--i:3"></i><i class="" style="--i:4"></i></span><b>30<em> FPS</em></b><small dir="rtl">اقتصادی</small></button>
  <button aria-pressed="false" data-val="60" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="" style="--i:2"></i><i class="" style="--i:3"></i><i class="" style="--i:4"></i></span><b>60<em> FPS</em></b><small dir="rtl">استاندارد</small></button>
  <button aria-pressed="false" data-val="90" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="" style="--i:2"></i><i class="" style="--i:3"></i><i class="" style="--i:4"></i></span><b>90<em> FPS</em></b><small dir="rtl">روان</small></button>
  <button aria-pressed="false" data-val="120" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="lit" style="--i:2"></i><i class="" style="--i:3"></i><i class="" style="--i:4"></i></span><b>120<em> FPS</em></b><small dir="rtl">گیمینگ</small></button>
  <button aria-pressed="false" data-val="144" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="lit" style="--i:2"></i><i class="" style="--i:3"></i><i class="" style="--i:4"></i></span><b>144<em> FPS</em></b><small dir="rtl">رقابتی</small></button>
  <button aria-pressed="false" data-val="165" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="lit" style="--i:2"></i><i class="" style="--i:3"></i><i class="" style="--i:4"></i></span><b>165<em> FPS</em></b><small dir="rtl">پرسرعت</small></button>
  <button aria-pressed="false" data-val="180" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="lit" style="--i:2"></i><i class="lit" style="--i:3"></i><i class="" style="--i:4"></i></span><b>180<em> FPS</em></b><small dir="rtl">پیشرفته</small></button>
  <button aria-pressed="false" data-val="200" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="lit" style="--i:2"></i><i class="lit" style="--i:3"></i><i class="" style="--i:4"></i></span><b>200<em> FPS</em></b><small dir="rtl">سریع</small></button>
  <button aria-pressed="false" data-val="220" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="lit" style="--i:2"></i><i class="lit" style="--i:3"></i><i class="" style="--i:4"></i></span><b>220<em> FPS</em></b><small dir="rtl">سفارشی</small></button>
  <button aria-pressed="false" data-val="240" type="button"><span class="rate-bars"><i class="lit" style="--i:1"></i><i class="lit" style="--i:2"></i><i class="lit" style="--i:3"></i><i class="" style="--i:4"></i></span><b>240<em> FPS</em></b><small dir="rtl">رقابتی +</small></button></div>`;
const eliteScene = `<div class="scene" id="elite-scene">
<svg aria-hidden="true" preserveaspectratio="xMidYMid slice" viewbox="0 0 480 330">
<defs>
<lineargradient id="elite-sky" x2="0" y2="1"><stop stop-color="#112033"></stop><stop offset=".55" stop-color="#2f4255"></stop><stop offset="1" stop-color="#0d131b"></stop></lineargradient>
<radialgradient id="elite-sun"><stop stop-color="#ffd59d" stop-opacity=".9"></stop><stop offset="1" stop-color="#f6ab59" stop-opacity="0"></stop></radialgradient>
<filter id="elite-sharpen"><feconvolvematrix id="elite-sharpMatrix" kernelmatrix="0 0 0 0 1 0 0 0 0" order="3" preservealpha="true"></feconvolvematrix></filter>
</defs>
<g filter="url(#elite-sharpen)" id="elite-artImage"><rect fill="url(#elite-sky)" height="330" width="480"></rect><circle cx="345" cy="120" fill="url(#elite-sun)" r="82"></circle><path d="M0 220 60 180 110 192 180 156 240 208 295 172 372 214 430 188 480 208V330H0Z" fill="#233240"></path><path d="M0 250 90 228 160 242 240 215 338 250 408 234 480 250V330H0Z" fill="#16222c"></path><g fill="#101820"><path d="M45 180h34v72H45zM90 165h26v87H90zM330 196h22v56h-22zM360 184h28v68h-28zM400 170h24v82h-24z"></path></g><g opacity=".45" stroke="#efbb61" stroke-width="2"><path d="M48 198h4m6 0h4m-14 9h4m6 0h4M364 205h4m6 0h4m-14 9h4m6 0h4"></path></g></g></svg>
<div class="sub" id="elite-sub">هنوز مأموریت تمام نشده است.</div>
</div>`;
