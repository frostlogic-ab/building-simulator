within BuildingSimulatorReference;
model Weather "The weather outside buildings/two-rooms: constant without sun, or real. The sky is as warm as the air"
  parameter Boolean isReal "Real weather of 2019, with sun";
  parameter Modelica.Units.SI.Temperature TConstant = TwoRooms.outdoorTemperature + 273.15;
  Buildings.BoundaryConditions.WeatherData.Bus weaBus;
  output Modelica.Units.SI.Temperature TOut = if isReal then 273.15 + hours.y[1] else TConstant;

protected
  constant Modelica.Units.SI.Angle DEGREE = Modelica.Constants.pi/180;
  parameter Modelica.Units.SI.Angle latitude = TwoRooms.latitude*DEGREE;
  Modelica.Units.SI.Time clock = time + TwoRooms.weatherStart*86400 "Since 1 January";
  // run-reference.mjs makes the file from assets/weather/stockholm-2019.csv. The engine goes from
  // hour to hour along the same curve, so that both get the same weather.
  Modelica.Blocks.Sources.CombiTimeTable hours(
    tableOnFile = isReal,
    tableName = "weather",
    fileName = "weather.txt",
    table = [0, 0, 0, 0; 1, 0, 0, 0],
    columns = 2:4,
    shiftTime = -TwoRooms.weatherStart*86400,
    smoothness = Modelica.Blocks.Types.Smoothness.MonotoneContinuousDerivative1) "Temperature, direct and diffuse sun";
  // Where the sun stands, as in Buildings.BoundaryConditions.WeatherData.ReaderTMY3.
  Buildings.BoundaryConditions.WeatherData.BaseClasses.LocalCivilTime localTime(
    timZon = TwoRooms.hoursAheadOfUtc*3600, lon = TwoRooms.longitude*DEGREE);
  Buildings.BoundaryConditions.WeatherData.BaseClasses.EquationOfTime equationOfTime;
  Buildings.BoundaryConditions.WeatherData.BaseClasses.SolarTime solarTime;
  Buildings.BoundaryConditions.SolarGeometry.BaseClasses.Declination declination;
  Buildings.BoundaryConditions.SolarGeometry.BaseClasses.SolarHourAngle hourAngle;
  Buildings.BoundaryConditions.SolarGeometry.BaseClasses.ZenithAngle zenith;
  Real direct = if isReal then max(0, hours.y[2]) else 0;
  Real diffuse = if isReal then max(0, hours.y[3]) else 0;
  // The bus takes only what is connected to it.
  Modelica.Blocks.Sources.RealExpression TDryBul(y = TOut);
  Modelica.Blocks.Sources.RealExpression TBlaSky(y = TOut);
  // Convection outdoors is a fixed coefficient, so the wind is not used.
  Modelica.Blocks.Sources.RealExpression winSpe(y = 0);
  Modelica.Blocks.Sources.RealExpression winDir(y = 0);
  Modelica.Blocks.Sources.RealExpression HDirNor(y = direct);
  Modelica.Blocks.Sources.RealExpression HDifHor(y = diffuse);
  Modelica.Blocks.Sources.RealExpression HGloHor(y = diffuse + direct*max(0, cos(zenith.zen)));
  Modelica.Blocks.Sources.RealExpression solZen(y = zenith.zen);
  Modelica.Blocks.Sources.RealExpression solAlt(y = Modelica.Constants.pi/2 - zenith.zen);
  Modelica.Blocks.Sources.RealExpression solDec(y = declination.decAng);
  Modelica.Blocks.Sources.RealExpression solHouAng(y = hourAngle.solHouAng);
  Modelica.Blocks.Sources.RealExpression solTim(y = solarTime.solTim);
  Modelica.Blocks.Sources.RealExpression cloTim(y = if isReal then clock else 0);
  Modelica.Blocks.Sources.RealExpression lat(y = latitude);
  Modelica.Blocks.Sources.RealExpression lon(y = TwoRooms.longitude*DEGREE);
  Modelica.Blocks.Sources.RealExpression alt(y = 0);

equation
  // The blocks do not take the time before 1 January, which a run in constant weather has.
  localTime.cloTim = if isReal then clock else 0;
  equationOfTime.nDay = if isReal then clock else 0;
  declination.nDay = if isReal then clock else 0;
  connect(localTime.locTim, solarTime.locTim);
  connect(equationOfTime.eqnTim, solarTime.equTim);
  connect(solarTime.solTim, hourAngle.solTim);
  zenith.lat = latitude;
  connect(declination.decAng, zenith.decAng);
  connect(hourAngle.solHouAng, zenith.solHouAng);

  connect(TDryBul.y, weaBus.TDryBul);
  connect(TBlaSky.y, weaBus.TBlaSky);
  connect(winSpe.y, weaBus.winSpe);
  connect(winDir.y, weaBus.winDir);
  connect(HDirNor.y, weaBus.HDirNor);
  connect(HDifHor.y, weaBus.HDifHor);
  connect(HGloHor.y, weaBus.HGloHor);
  connect(solZen.y, weaBus.solZen);
  connect(solAlt.y, weaBus.solAlt);
  connect(solDec.y, weaBus.solDec);
  connect(solHouAng.y, weaBus.solHouAng);
  connect(solTim.y, weaBus.solTim);
  connect(cloTim.y, weaBus.cloTim);
  connect(lat.y, weaBus.lat);
  connect(lon.y, weaBus.lon);
  connect(alt.y, weaBus.alt);
end Weather;
