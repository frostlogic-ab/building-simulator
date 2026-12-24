within BuildingSimulatorReference;
model ConstantWeather "Constant outdoor temperature, no sun, and a sky as warm as the air"
  parameter Modelica.Units.SI.Temperature TOut "Outdoor temperature";

  Buildings.BoundaryConditions.WeatherData.Bus weaBus;

protected
  Modelica.Blocks.Sources.Constant temperature(k = TOut);
  Modelica.Blocks.Sources.Constant zero(k = 0);
  Modelica.Blocks.Sources.Constant sunBelowHorizon(k = -Modelica.Constants.pi/4);
  Modelica.Blocks.Sources.Constant zenith(k = 3*Modelica.Constants.pi/4);

equation
  connect(temperature.y, weaBus.TDryBul);
  connect(temperature.y, weaBus.TBlaSky);
  // Convection outdoors is a fixed coefficient, so the wind is not used.
  connect(zero.y, weaBus.winSpe);
  connect(zero.y, weaBus.winDir);
  connect(zero.y, weaBus.HDirNor);
  connect(zero.y, weaBus.HGloHor);
  connect(zero.y, weaBus.HDifHor);
  connect(sunBelowHorizon.y, weaBus.solAlt);
  connect(zenith.y, weaBus.solZen);
  connect(zero.y, weaBus.solDec);
  connect(zero.y, weaBus.solHouAng);
  connect(zero.y, weaBus.solTim);
  connect(zero.y, weaBus.cloTim);
  connect(zero.y, weaBus.lat);
  connect(zero.y, weaBus.lon);
  connect(zero.y, weaBus.alt);
end ConstantWeather;
